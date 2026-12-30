use std::time::Duration;

use anyhow::{bail, Context, Result};
use pcbcraft_application::parts::{
    DatasheetCatalog, FileBody, FileFetch, FileKind, ProductCard, RemoteFile,
};
use pcbcraft_domain::parts::{
    lcsc_keyword, lcsc_matches, lcsc_number, parse_quantity, ElecParam, LcscQuery, PartRecord,
    ProductAttributes, Supplier, SupplierCatalog,
};

const SEARCH: &str =
    "https://jlcpcb.com/api/overseas-pcb-order/v1/shoppingCart/smtGood/selectSmtComponentList/v2";
const PART_PAGE: &str = "https://jlcpcb.com/partdetail";
const DETAIL: &str = "https://wmsc.lcsc.com/ftps/wm/product/detail";

pub struct LcscCatalog {
    pub in_stock: bool,
    pub basic_only: bool,
}

impl Default for LcscCatalog {
    fn default() -> Self {
        Self {
            in_stock: true,
            basic_only: false,
        }
    }
}

/// Rows per request; the search endpoint caps `pageSize` at 50.
const PAGE_SIZE: u32 = 50;
/// Pages read for one keyword while the filters leave less than a page of parts.
const MAX_PAGES: u32 = 4;

type Post<'a> = dyn FnMut(&serde_json::Value) -> Result<serde_json::Value> + 'a;

impl SupplierCatalog for LcscCatalog {
    type Query = LcscQuery;

    fn supplier(&self) -> Supplier {
        Supplier::Lcsc
    }

    /// Exact lookup by LCSC number. `in_stock` and `basic_only` are search
    /// filters and are not applied here: an out-of-stock or extended part is
    /// still returned (with its stock count) so callers can judge it.
    fn fetch(&self, part_ids: &[String]) -> Result<Vec<PartRecord>> {
        fetch_with(part_ids, &mut |body| post_raw(body))
    }

    fn search(&self, query: &LcscQuery) -> Result<Vec<PartRecord>> {
        search_with(query, self.in_stock, self.basic_only, &mut |body| {
            post_raw(body)
        })
    }
}

fn fetch_with(part_ids: &[String], post: &mut Post) -> Result<Vec<PartRecord>> {
    let mut records: Vec<PartRecord> = Vec::new();
    for id in part_ids {
        if records
            .iter()
            .any(|record| record.part_id.eq_ignore_ascii_case(id))
        {
            continue;
        }
        let body = request_body(id, false, false, PAGE_SIZE, None);
        let page = parse_page(&post(&body)?)?;
        match page
            .records
            .into_iter()
            .find(|record| record.part_id.eq_ignore_ascii_case(id))
        {
            Some(record) => records.push(record),
            None => bail!("LCSC has no part {id}"),
        }
    }
    Ok(records)
}

/// One search per accepted package, because the keyword names only one.
fn search_with(
    query: &LcscQuery,
    in_stock: bool,
    basic_only: bool,
    post: &mut Post,
) -> Result<Vec<PartRecord>> {
    let mut found: Vec<PartRecord> = Vec::new();
    for package in 0..query.package.len().max(1) {
        let mut one = query.clone();
        one.package = query.package.get(package).cloned().into_iter().collect();
        for record in search_package(&one, in_stock, basic_only, post)? {
            if found.iter().all(|have| have.part_id != record.part_id) {
                found.push(record);
            }
        }
    }
    Ok(found)
}

fn search_package(
    query: &LcscQuery,
    in_stock: bool,
    basic_only: bool,
    post: &mut Post,
) -> Result<Vec<PartRecord>> {
    let keyword = lcsc_keyword(query);
    let mut found = Vec::new();
    for number in 1..=MAX_PAGES {
        let mut body = request_body(&keyword, in_stock, basic_only, PAGE_SIZE, None);
        body["currentPage"] = serde_json::json!(number);
        let page = parse_page(&post(&body)?)?;
        found.extend(
            page.records
                .into_iter()
                .filter(|record| lcsc_matches(record, query)),
        );
        let exhausted = page.rows < PAGE_SIZE as usize
            || page
                .total
                .is_some_and(|total| u64::from(number * PAGE_SIZE) >= total);
        if found.len() >= PAGE_SIZE as usize || exhausted {
            break;
        }
    }
    Ok(found)
}

impl LcscCatalog {
    /// Keyword plus the caller's product attributes. Package words in the
    /// keyword are not turned into a package filter; that filter is `package`.
    /// A keyword that is a number of the catalog gives that part, in stock or
    /// not, and not those with a similar number.
    pub fn search_attributes(
        &self,
        keyword: &str,
        attributes: &ProductAttributes,
        limit: u32,
    ) -> Result<Vec<PartRecord>> {
        self.search_attributes_with(keyword, attributes, limit, &mut |body| post_raw(body))
    }

    fn search_attributes_with(
        &self,
        keyword: &str,
        attributes: &ProductAttributes,
        limit: u32,
        post: &mut Post,
    ) -> Result<Vec<PartRecord>> {
        // C0402 is a package: no number begins with a zero.
        let number = lcsc_number(keyword).filter(|number| !number.starts_with("C0"));
        if let Some(number) = number.filter(|_| attributes.is_empty()) {
            return fetch_with(&[number], post);
        }
        let body = request_body(
            keyword,
            self.in_stock,
            self.basic_only,
            limit,
            Some(attributes),
        );
        Ok(parse_page(&post(&body)?)?.records)
    }
}

fn request_body(
    keyword: &str,
    in_stock: bool,
    basic_only: bool,
    limit: u32,
    attributes: Option<&ProductAttributes>,
) -> serde_json::Value {
    let mut body = serde_json::json!({
        "currentPage": 1,
        "pageSize": limit.min(PAGE_SIZE),
        "keyword": keyword,
        "searchType": 2
    });
    if in_stock {
        body["presaleType"] = serde_json::json!("stock");
    }
    if basic_only {
        body["componentLibTypes"] = serde_json::json!(["base"]);
        body["preferredComponentFlag"] = serde_json::json!(true);
    }
    if let Some(attributes) = attributes {
        if !attributes.package.is_empty() {
            body["componentSpecificationList"] = serde_json::json!(attributes.package);
        }
        if !attributes.manufacturer.is_empty() {
            body["componentBrandList"] = serde_json::json!(attributes.manufacturer);
        }
        if !attributes.attributes.is_empty() {
            let list = attributes
                .attributes
                .iter()
                .map(|(name, values)| {
                    let mut entry = serde_json::Map::new();
                    entry.insert(name.clone(), serde_json::json!(values));
                    serde_json::Value::Object(entry)
                })
                .collect::<Vec<_>>();
            body["componentAttributeList"] = serde_json::Value::Array(list);
        }
    } else if keyword.split_whitespace().any(looks_like_package) {
        let packages: Vec<&str> = keyword
            .split_whitespace()
            .filter(|part| looks_like_package(part))
            .collect();
        body["componentSpecificationList"] = serde_json::json!(packages);
    }
    body
}

struct Page {
    records: Vec<PartRecord>,
    /// Rows the server sent, before records that fail to parse are dropped.
    rows: usize,
    total: Option<u64>,
}

fn post_raw(body: &serde_json::Value) -> Result<serde_json::Value> {
    super::http::post_json(SEARCH, body).context("LCSC search")
}

fn parse_page(payload: &serde_json::Value) -> Result<Page> {
    check_code(payload)?;
    let list = rows(payload);
    Ok(Page {
        records: list.iter().filter_map(record_from).collect(),
        rows: list.len(),
        total: payload
            .pointer("/data/componentPageInfo/total")
            .and_then(|value| value.as_u64()),
    })
}

fn check_code(payload: &serde_json::Value) -> Result<()> {
    if payload.get("code").and_then(|code| code.as_i64()) != Some(200) {
        let message = payload
            .get("message")
            .and_then(|value| value.as_str())
            .unwrap_or("API error");
        bail!("LCSC: {message}");
    }
    Ok(())
}

fn rows(payload: &serde_json::Value) -> &[serde_json::Value] {
    let list = payload.pointer("/data/componentPageInfo/list");
    let list = list.and_then(|value| value.as_array());
    list.map(Vec::as_slice).unwrap_or_default()
}

/// Price of the smallest tier: the one with the lowest `startNumber`, not
/// whichever tier the API lists first, with that tier's quantity. The
/// overseas jlcpcb.com endpoint quotes USD and sends no currency field, so
/// the value is taken as USD. A tier without `startNumber` has no quantity.
fn unit_price(value: &serde_json::Value) -> Option<(f64, Option<u64>)> {
    let tiers = value.get("componentPrices")?.as_array()?;
    tiers
        .iter()
        .filter_map(|tier| {
            let price = tier.get("productPrice")?.as_f64()?;
            let start = tier.get("startNumber").and_then(|value| value.as_u64());
            Some((price, start))
        })
        .min_by_key(|(_, start)| start.unwrap_or(u64::MAX))
}

fn looks_like_package(text: &str) -> bool {
    let digits = text.chars().filter(|c| c.is_ascii_digit()).count();
    digits >= 4 && text.chars().all(|c| c.is_ascii_digit())
}

fn record_from(value: &serde_json::Value) -> Option<PartRecord> {
    let part_id = value.get("componentCode")?.as_str()?.to_string();
    // Extended parts JLCPCB assembles without a loading fee, like the basic ones
    // (Economic assembly). `basic_only` asks for both.
    let preferred = value.get("preferredComponentFlag") == Some(&serde_json::json!(true));
    let mut parameters = Vec::new();
    if let Some(attrs) = value.get("attributes").and_then(|value| value.as_array()) {
        for attr in attrs {
            // An attribute without a name or a value says nothing about the part.
            let text_of = |key: &str| attr.get(key).and_then(|value| value.as_str());
            let (Some(name), Some(text)) = (
                text_of("attribute_name_en"),
                text_of("attribute_value_name"),
            ) else {
                continue;
            };
            let (name, text) = (name.to_string(), text.to_string());
            if text == "-" || text.is_empty() {
                continue;
            }
            let si = parse_quantity(&text).ok().map(|quantity| quantity.si);
            parameters.push(ElecParam {
                name,
                value: text,
                si,
            });
        }
    }
    Some(PartRecord {
        supplier: Supplier::Lcsc,
        part_id,
        mpn: value
            .get("componentModelEn")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
        manufacturer: value
            .get("componentBrandEn")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
        package: value
            .get("componentSpecificationEn")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
        category: value
            .get("componentTypeEn")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
        description: value
            .get("describe")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
        stock: value.get("stockCount").and_then(|value| value.as_u64()),
        price: unit_price(value).map(|(price, _)| price),
        price_quantity: unit_price(value).and_then(|(_, quantity)| quantity),
        library: value
            .get("componentLibraryType")
            .and_then(|value| value.as_str())
            .map(|text| match (text, preferred) {
                ("base", _) => "basic".into(),
                (_, true) => "preferred".into(),
                _ => "extended".into(),
            }),
        parameters,
    })
}

/// Product photos, RoHS files, and EasyEDA drawings for one LCSC number.
/// The datasheet URL is `ProductCard::datasheet_url`. `pdfLinkUrl` is ignored:
/// on the live API it is either null or the same address as `pdfUrl`.
#[derive(Debug, Default, Clone, Copy)]
pub struct LcscDatasheets;

impl DatasheetCatalog for LcscDatasheets {
    fn name(&self) -> &'static str {
        "LCSC"
    }

    fn card(&self, lcsc: &str) -> Result<Option<ProductCard>> {
        let url = format!("{DETAIL}?productCode={lcsc}");
        product_card(&super::http::get_json(&url).context("product detail")?)
    }
}

/// The datasheets that JLCPCB keeps for the parts it assembles. It has parts that
/// LCSC no longer has a page for.
#[derive(Debug, Default, Clone, Copy)]
pub struct JlcpcbDatasheets;

impl DatasheetCatalog for JlcpcbDatasheets {
    fn name(&self) -> &'static str {
        "JLCPCB"
    }

    fn card(&self, lcsc: &str) -> Result<Option<ProductCard>> {
        let body = request_body(lcsc, false, false, PAGE_SIZE, None);
        assembly_card(lcsc, &post_raw(&body)?)
    }
}

/// The search finds numbers that only begin like the one that was asked for.
fn assembly_card(lcsc: &str, payload: &serde_json::Value) -> Result<Option<ProductCard>> {
    check_code(payload)?;
    let mut rows = rows(payload).iter();
    let own = rows.find(|row| text_at(row, "componentCode").eq_ignore_ascii_case(lcsc));
    Ok(own.map(|row| ProductCard {
        lcsc: lcsc.to_string(),
        mpn: text_at(row, "componentModelEn"),
        manufacturer: text_at(row, "componentBrandEn"),
        // `dataManualUrl` is a page of LCSC, and not a file.
        datasheet_url: absolute_url(&text_at(row, "dataManualFileAccessIdUrl")),
        datasheet_page: Some(format!("{PART_PAGE}/{lcsc}")),
        extras: Vec::new(),
    }))
}

impl FileFetch for LcscDatasheets {
    fn get(&self, url: &str) -> Result<FileBody> {
        let body = super::http::get_bytes(url, Duration::from_secs(120))?;
        Ok(FileBody {
            bytes: body.bytes,
            content_type: body.content_type,
        })
    }
}

/// Nothing for a number that LCSC has no page for.
fn product_card(value: &serde_json::Value) -> Result<Option<ProductCard>> {
    if value.get("code").and_then(json_code) != Some(200) {
        let message = value
            .get("msg")
            .and_then(|item| item.as_str())
            .or_else(|| value.get("message").and_then(|item| item.as_str()))
            .filter(|text| !text.is_empty())
            .unwrap_or("API error");
        bail!("{message}");
    }
    let Some(result) = value.get("result").filter(|item| item.is_object()) else {
        return Ok(None);
    };
    let lcsc = text_at(result, "productCode");
    if lcsc.is_empty() {
        return Ok(None);
    }
    let mut extras = Vec::new();
    if let Some(images) = result.get("productImages").and_then(|item| item.as_array()) {
        for image in images {
            let Some(raw) = image.as_str() else {
                continue;
            };
            let url = absolute_url(raw);
            if url.is_empty() {
                continue;
            }
            let Some(name) = image_name(&url) else {
                continue;
            };
            push_named(
                &mut extras,
                RemoteFile {
                    name,
                    url,
                    kind: FileKind::Jpeg,
                },
            );
        }
    }
    if let Some(certs) = result.get("rohsCertList").and_then(|item| item.as_array()) {
        for cert in certs {
            let url = absolute_url(&text_at(cert, "url"));
            if url.is_empty() {
                continue;
            }
            let code = sanitize_token(&text_at(cert, "fileCode"));
            let code = if code.is_empty() {
                "cert".to_string()
            } else {
                code
            };
            let (ext, kind) = match url_extension(&url).as_deref() {
                Some("zip") => ("zip", FileKind::Zip),
                _ => ("pdf", FileKind::Pdf),
            };
            push_named(
                &mut extras,
                RemoteFile {
                    name: format!("rohs-{code}.{ext}"),
                    url,
                    kind,
                },
            );
        }
    }
    if let Some(eda) = result.get("edaSvgInfo").filter(|item| item.is_object()) {
        push_svg(&mut extras, "symbol.svg", &text_at(eda, "schSvg"));
        push_svg(&mut extras, "footprint.svg", &text_at(eda, "pcbSvg"));
    }
    Ok(Some(ProductCard {
        lcsc,
        mpn: text_at(result, "productModel"),
        manufacturer: text_at(result, "brandNameEn"),
        datasheet_url: absolute_url(&text_at(result, "pdfUrl")),
        datasheet_page: None,
        extras,
    }))
}

fn push_svg(extras: &mut Vec<RemoteFile>, name: &str, url: &str) {
    let url = absolute_url(url);
    if url.is_empty() {
        return;
    }
    push_named(
        extras,
        RemoteFile {
            name: name.to_string(),
            url,
            kind: FileKind::Svg,
        },
    );
}

fn push_named(extras: &mut Vec<RemoteFile>, mut file: RemoteFile) {
    file.name = unique_name(extras, &file.name);
    extras.push(file);
}

fn unique_name(files: &[RemoteFile], name: &str) -> String {
    if files.iter().all(|have| have.name != name) {
        return name.to_string();
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut index = 2;
    loop {
        let candidate = if ext.is_empty() {
            format!("{stem}-{index}")
        } else {
            format!("{stem}-{index}.{ext}")
        };
        if files.iter().all(|have| have.name != candidate) {
            return candidate;
        }
        index += 1;
    }
}

fn image_name(url: &str) -> Option<String> {
    let file = url_file_name(url)?.to_ascii_lowercase();
    if file.contains("_blank") {
        return None;
    }
    if file.contains("_front") {
        return Some("front.jpg".into());
    }
    if file.contains("_back") {
        return Some("back.jpg".into());
    }
    let name = sanitize_token(&url_file_name(url)?);
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn url_file_name(url: &str) -> Option<String> {
    let path = url.split('?').next().unwrap_or(url);
    let name = path.rsplit('/').next().unwrap_or("").trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn url_extension(url: &str) -> Option<String> {
    let name = url_file_name(url)?;
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    if ext.len() <= 5 && ext.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        Some(ext)
    } else {
        None
    }
}

fn absolute_url(url: &str) -> String {
    let url = url.trim();
    if let Some(rest) = url.strip_prefix("//") {
        format!("https://{rest}")
    } else if url.starts_with("https://") || url.starts_with("http://") {
        url.to_string()
    } else {
        String::new()
    }
}

/// Empty when nothing usable is left, including names made only of dots.
fn sanitize_token(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    let out = out.trim_matches('-');
    if out.chars().all(|ch| ch == '.') {
        String::new()
    } else {
        out.to_string()
    }
}

fn text_at(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn json_code(value: &serde_json::Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::parts::parse_product_attributes_text;

    #[test]
    fn a_keyword_package_stays_on_the_alternatives_request() {
        let body = request_body("resistor 0805", true, false, 10, None);
        assert_eq!(body["keyword"], "resistor 0805");
        assert_eq!(body["pageSize"], 10);
        assert_eq!(body["presaleType"], "stock");
        assert_eq!(
            body["componentSpecificationList"],
            serde_json::json!(["0805"])
        );
        assert!(body.get("componentAttributeList").is_none());
    }

    #[test]
    fn product_attributes_are_the_catalog_filters() {
        let attributes = parse_product_attributes_text(
            r#"{"package":["0805","0603"],"manufacturer":"Yageo","Resistance":"10kΩ","Tolerance":["±1%"]}"#,
        )
        .unwrap();
        let body = request_body("resistor 0805", true, true, 80, Some(&attributes));
        assert_eq!(body["keyword"], "resistor 0805");
        assert_eq!(body["pageSize"], 50);
        assert_eq!(body["componentLibTypes"], serde_json::json!(["base"]));
        assert_eq!(body["preferredComponentFlag"], true);
        assert_eq!(
            body["componentSpecificationList"],
            serde_json::json!(["0805", "0603"])
        );
        assert_eq!(body["componentBrandList"], serde_json::json!(["Yageo"]));
        assert_eq!(
            body["componentAttributeList"],
            serde_json::json!([
                {"Resistance": ["10kΩ"]},
                {"Tolerance": ["±1%"]}
            ])
        );
    }

    #[test]
    fn an_explicit_attribute_set_does_not_guess_a_package_from_the_keyword() {
        let body = request_body(
            "resistor 0805",
            false,
            false,
            10,
            Some(&ProductAttributes::default()),
        );
        assert!(body.get("componentSpecificationList").is_none());
        assert!(body.get("presaleType").is_none());
    }

    #[test]
    fn a_product_detail_keeps_the_datasheet_and_the_other_files() {
        let card = product_card(&sample_detail()).unwrap().unwrap();
        assert_eq!(card.lcsc, "C55266");
        assert_eq!(card.mpn, "TPS2553DBVR");
        assert_eq!(card.manufacturer, "TI");
        assert_eq!(
            card.datasheet_url,
            "https://datasheet.lcsc.com/datasheet/pdf/abc.pdf?productCode=C55266"
        );
        let names: Vec<_> = card.extras.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "front.jpg",
                "back.jpg",
                "rohs-wj1.pdf",
                "rohs-wj2.zip",
                "symbol.svg",
                "footprint.svg",
            ]
        );
        assert!(card
            .extras
            .iter()
            .any(|file| file.url == "https://image.easyeda.com/component_svgs/prod/sch.svg"));
        assert!(card
            .extras
            .iter()
            .any(|file| file.kind == FileKind::Zip && file.name == "rohs-wj2.zip"));
        assert!(card.extras.iter().all(|file| !file.name.contains("blank")));
    }

    #[test]
    fn a_part_without_a_datasheet_is_told_from_one_without_a_page() {
        let mut detail = sample_detail();
        detail["result"]["pdfUrl"] = serde_json::json!("");
        let card = product_card(&detail).unwrap().unwrap();
        assert_eq!(card.datasheet_url, "");

        let unknown = serde_json::json!({"code": 200, "result": null});
        assert_eq!(product_card(&unknown).unwrap(), None);

        let closed = serde_json::json!({"code": 500, "msg": "closed"});
        let err = product_card(&closed).unwrap_err();
        assert!(err.to_string().contains("closed"), "{err}");
    }

    #[test]
    fn jlcpcb_has_a_datasheet_for_a_part_that_lcsc_has_no_page_for() {
        let file = "https://files.example/8755-C98354.pdf?x-oss-expires=1800&x-oss-signature=ab";
        let mut own = row("C98354", "2520", 5);
        own["componentBrandEn"] = serde_json::json!("Sunlord");
        own["dataManualUrl"] = serde_json::json!("https://www.lcsc.com/datasheet/C98354.pdf");
        own["dataManualFileAccessIdUrl"] = serde_json::json!(file);
        let found = page(vec![row("C983540", "0402", 1), own], 2);
        let card = assembly_card("C98354", &found).unwrap().unwrap();
        assert_eq!(card.mpn, "MPN-C98354");
        assert_eq!(card.manufacturer, "Sunlord");
        assert_eq!(card.datasheet_url, file);
        let shown = "https://jlcpcb.com/partdetail/C98354";
        assert_eq!(card.datasheet_page.as_deref(), Some(shown));

        assert_eq!(assembly_card("C9835", &found).unwrap(), None);
        let bare = assembly_card("C983540", &found).unwrap().unwrap();
        assert_eq!(bare.datasheet_url, "");
    }

    fn row(code: &str, package: &str, stock: u64) -> serde_json::Value {
        serde_json::json!({
            "componentCode": code,
            "componentModelEn": format!("MPN-{code}"),
            "componentSpecificationEn": package,
            "stockCount": stock,
            "componentPrices": [
                {"startNumber": 100, "endNumber": 499, "productPrice": 0.02},
                {"startNumber": 1, "endNumber": 99, "productPrice": 0.05}
            ]
        })
    }

    fn page(rows: Vec<serde_json::Value>, total: u64) -> serde_json::Value {
        serde_json::json!({
            "code": 200,
            "data": {"componentPageInfo": {"total": total, "list": rows}}
        })
    }

    #[test]
    fn an_out_of_stock_part_is_fetched_with_stock_zero() {
        let mut bodies = Vec::new();
        let records = fetch_with(&["c2040".into()], &mut |body| {
            bodies.push(body.clone());
            Ok(page(
                vec![row("C20401", "LQFP-48", 9), row("C2040", "QFN-56", 0)],
                2,
            ))
        })
        .unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].part_id, "C2040");
        assert_eq!(records[0].stock, Some(0));
        assert!(bodies[0].get("presaleType").is_none());
        assert!(bodies[0].get("componentLibTypes").is_none());
        assert_eq!(bodies[0]["pageSize"], 50);
    }

    #[test]
    fn a_fetch_without_the_exact_code_is_no_part() {
        let err = fetch_with(&["C2040".into()], &mut |_| {
            Ok(page(vec![row("C20401", "LQFP-48", 9)], 1))
        })
        .unwrap_err();
        assert!(err.to_string().contains("no part C2040"), "{err}");
    }

    #[test]
    fn a_number_of_the_catalog_is_asked_for_by_its_number() {
        let search = |keyword: &str, attributes: &ProductAttributes| {
            let mut asked = Vec::new();
            let found = LcscCatalog::default().search_attributes_with(
                keyword,
                attributes,
                10,
                &mut |body| {
                    asked.push(body.clone());
                    let rows = vec![row("C457830", "0805", 9), row("C45783", "1210", 0)];
                    Ok(page(rows, 2))
                },
            );
            let ids: Vec<String> = found.unwrap().into_iter().map(|own| own.part_id).collect();
            (ids, asked[0].get("presaleType").is_some())
        };
        let nothing = ProductAttributes::default();
        assert_eq!(search(" c45783", &nothing), (vec!["C45783".into()], false));
        let both = vec!["C457830".to_string(), "C45783".to_string()];
        for word in ["C0402", "C", "C45783 capacitor"] {
            assert_eq!(search(word, &nothing), (both.clone(), true), "{word}");
        }
        let package = parse_product_attributes_text(r#"{"package": "1210"}"#).unwrap();
        assert_eq!(search("C45783", &package), (both, true));
    }

    #[test]
    fn a_repeated_part_id_is_fetched_once() {
        let mut calls = 0;
        let records = fetch_with(&["C1".into(), "c1".into()], &mut |_| {
            calls += 1;
            Ok(page(vec![row("C1", "0805", 5)], 1))
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(records.len(), 1);
    }

    #[test]
    fn the_price_is_the_single_unit_tier() {
        let record = record_from(&row("C1", "0805", 5)).unwrap();
        assert_eq!(record.price, Some(0.05));
        assert_eq!(record.price_quantity, Some(1));
    }

    #[test]
    fn a_tier_without_a_start_keeps_its_price_and_has_no_quantity() {
        let mut value = row("C1", "0805", 5);
        value["componentPrices"] = serde_json::json!([{"productPrice": 0.07}]);
        let record = record_from(&value).unwrap();
        assert_eq!(record.price, Some(0.07));
        assert_eq!(record.price_quantity, None);
    }

    #[test]
    fn a_package_filter_reads_later_pages_until_it_matches() {
        let query = LcscQuery {
            category: "regulator".into(),
            package: vec!["SOT-23-5".into()],
            constraints: Default::default(),
        };
        let mut pages = Vec::new();
        let found = search_with(&query, true, false, &mut |body| {
            let number = body["currentPage"].as_u64().unwrap();
            pages.push(number);
            let rows = if number == 1 {
                (0..50)
                    .map(|n| row(&format!("C{n}"), "SOT-223", 1))
                    .collect()
            } else {
                vec![row("C900", "SOT-23-5", 1)]
            };
            Ok(page(rows, 51))
        })
        .unwrap();
        assert_eq!(pages, vec![1, 2]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].part_id, "C900");
    }

    #[test]
    fn every_accepted_package_is_searched() {
        let query = LcscQuery {
            category: "mcu".into(),
            package: vec!["LQFP-48".into(), "QFN-48".into()],
            constraints: Default::default(),
        };
        let found = search_with(&query, true, false, &mut |body| {
            let qfn = body["keyword"].as_str().unwrap().contains("QFN");
            let rows = if qfn {
                vec![row("C2", "QFN-48-EP(7x7)", 1)]
            } else {
                vec![row("C1", "LQFP-48(7x7)", 1), row("C3", "LQFP-64", 1)]
            };
            Ok(page(rows, 2))
        })
        .unwrap();
        let ids: Vec<&str> = found.iter().map(|record| record.part_id.as_str()).collect();
        assert_eq!(ids, vec!["C1", "C2"]);
    }

    #[test]
    fn a_preferred_part_is_told_from_an_extended_one() {
        let library = |kind: &str, preferred: bool| {
            let mut value = row("C1", "0805", 5);
            value["componentLibraryType"] = serde_json::json!(kind);
            value["preferredComponentFlag"] = serde_json::json!(preferred);
            record_from(&value).unwrap().library.unwrap()
        };
        assert_eq!(library("base", false), "basic");
        assert_eq!(library("expand", true), "preferred");
        assert_eq!(library("expand", false), "extended");
    }

    #[test]
    fn an_attribute_without_a_value_does_not_hide_the_part() {
        let mut value = row("C1", "0805", 5);
        value["attributes"] = serde_json::json!([
            {"attribute_name_en": "Notes", "attribute_value_name": null},
            {"attribute_name_en": "Resistance", "attribute_value_name": "10kΩ"}
        ]);
        let record = record_from(&value).unwrap();
        assert_eq!(record.parameters.len(), 1);
        assert_eq!(record.parameters[0].name, "Resistance");
    }

    #[test]
    fn a_search_without_a_package_filter_reads_one_page() {
        let query = LcscQuery {
            category: "regulator".into(),
            package: Vec::new(),
            constraints: Default::default(),
        };
        let mut calls = 0;
        let found = search_with(&query, true, false, &mut |_| {
            calls += 1;
            Ok(page(
                (0..50)
                    .map(|n| row(&format!("C{n}"), "SOT-223", 1))
                    .collect(),
                500,
            ))
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(found.len(), 50);
    }

    #[test]
    fn dot_names_are_not_file_names() {
        assert_eq!(sanitize_token(".."), "");
        assert_eq!(sanitize_token("."), "");
        assert_eq!(sanitize_token("/../"), "");
        assert_eq!(sanitize_token("a..b.pdf"), "a..b.pdf");
        assert_eq!(image_name("https://x.test/img/.."), None);
    }

    fn sample_detail() -> serde_json::Value {
        serde_json::json!({
            "code": 200,
            "result": {
                "productCode": "C55266",
                "productModel": "TPS2553DBVR",
                "brandNameEn": "TI",
                "pdfUrl": "https://datasheet.lcsc.com/datasheet/pdf/abc.pdf?productCode=C55266",
                "pdfLinkUrl": "https://datasheet.lcsc.com/datasheet/pdf/abc.pdf?productCode=C55266",
                "productImages": [
                    "https://assets.lcsc.com/images/lcsc/900x900/x_C55266_front.jpg",
                    "https://assets.lcsc.com/images/lcsc/900x900/x_C55266_back.jpg",
                    "https://assets.lcsc.com/images/lcsc/900x900/x_C55266_blank.jpg"
                ],
                "rohsCertList": [
                    {"fileCode": "wj1", "fileName": "cert.pdf", "url": "https://datasheet.lcsc.com/certification/rohs/a.pdf"},
                    {"fileCode": "wj2", "fileName": "cert.zip", "url": "https://datasheet.lcsc.com/certification/rohs/b.zip"}
                ],
                "edaSvgInfo": {
                    "schSvg": "//image.easyeda.com/component_svgs/prod/sch.svg",
                    "pcbSvg": "//image.easyeda.com/component_svgs/prod/pcb.svg?t=1"
                }
            }
        })
    }
}
