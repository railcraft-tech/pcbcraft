use anyhow::{ensure, Context, Result};
use pcbcraft_application::ports::{FoundWidth, ImpedanceCalculator, LineQuestion};
use pcbcraft_domain::stackup::Line;
use serde_json::{json, Value};

use super::cache::CALCULATIONS;
use super::lines::{check, request, width_mm, Request, Tables};
use super::socket::{answers, Socket};
use super::Jlcpcb;

const COPPER: &str = "jlcTools/impedance/impedance-config/copper-trace-width/list";
const MASK: &str = "jlcTools/impedance/impedance-config/coverlay/list";
/// The page takes this for every material.
const EPSILON: f64 = 4.3;

impl Jlcpcb {
    fn tables(&self) -> Result<Tables> {
        let copper = self.table(COPPER, &json!({}))?;
        let mask = self.table(MASK, &json!({}))?;
        Tables::read(&copper.answer, &mask.answer)
    }
}

/// What the answer to a request is kept under.
fn key(request: &Request) -> Value {
    json!({"mark": request.mark, "args": request.args})
}

impl ImpedanceCalculator for Jlcpcb {
    fn epsilon(&self) -> Option<f64> {
        Some(EPSILON)
    }

    fn check(&self, question: &LineQuestion) -> Result<()> {
        check(question)
    }

    fn solve(&self, questions: &[LineQuestion]) -> Result<Vec<Result<FoundWidth>>> {
        let tables = self.tables()?;
        let requests = questions.iter().map(|own| request(own, &tables));
        let requests: Vec<Request> = requests.collect::<Result<_>>()?;
        let mut known: Vec<Option<Result<Value>>> = Vec::new();
        for own in &requests {
            let kept = self.cache.get(&key(own), CALCULATIONS);
            known.push(kept.map(|own| Ok(own.answer)));
        }
        let open: Vec<usize> = (0..requests.len())
            .filter(|index| known[*index].is_none())
            .collect();
        if !open.is_empty() {
            let asked: Vec<Request> = open.iter().map(|own| requests[*own].clone()).collect();
            let found = answers(&mut self.socket.borrow_mut(), Socket::open, &asked)?;
            for ((index, request), own) in open.into_iter().zip(&asked).zip(found) {
                if let Ok(own) = &own {
                    if own["dResultValid"] == 1 {
                        self.cache.put(&key(request), own);
                    }
                }
                known[index] = Some(own);
            }
        }
        let own = questions.iter().zip(known).map(|(question, own)| {
            let own = own.context("no answer")??;
            read(question, &own)
        });
        Ok(own.collect())
    }

    fn assumes(&self, line: &Line) -> Vec<String> {
        let mut own = vec![
            "copper, sloped sides, and solder mask are what JLCPCB's page takes for this copper weight"
                .to_string(),
        ];
        if line.is_outer() && line.copper_mm > 0.05 {
            own.push(
                "JLCPCB's page calculates 2 oz outside, but its guide says that impedance control is not offered for it"
                    .into(),
            );
        }
        own
    }
}

fn read(question: &LineQuestion, own: &Value) -> Result<FoundWidth> {
    let ohms = own["dImpedance"].as_f64().filter(|own| *own > 0.0);
    let ohms = ohms.context("the calculator of JLCPCB sent no impedance")?;
    let mut width = question.line.track.width;
    if let Some(wanted) = question.ohms {
        width = width_mm(own).context("the calculator of JLCPCB sent no width")?;
        // At the end of its range it hands back what it has there.
        ensure!(
            (ohms - wanted).abs() < 0.01 * wanted,
            "the calculator of JLCPCB found no width for {wanted} Ω: {width:.2} mm has {ohms:.1} Ω"
        );
    }
    ensure!(
        own["dResultValid"] == 1,
        "the calculator of JLCPCB calls its own answer not valid"
    );
    Ok(FoundWidth {
        width_mm: width,
        ohms,
        epsilon_eff: own["dErEff"].as_f64().filter(|own| *own >= 1.0),
    })
}

#[cfg(test)]
mod tests {
    use super::super::lines::tests::line;
    use super::*;

    #[test]
    fn an_answer_is_read_only_when_it_fits_the_question() {
        let wanted = LineQuestion {
            line: line(true, 0.035),
            ohms: Some(50.0),
        };
        let answer = |ohms: f64, valid: u8| {
            json!({
                "dImpedance": ohms, "dErEff": 3.2, "dDelay": 6.0, "dResultValid": valid,
                "jBackCalc": {"W1": 14.036, "W2": 13.536},
            })
        };
        let own = read(&wanted, &answer(49.994, 1)).unwrap();
        assert!((own.width_mm - 0.356_514).abs() < 1e-6);
        assert_eq!((own.ohms, own.epsilon_eff), (49.994, Some(3.2)));
        assert!(read(&wanted, &answer(49.994, 0)).is_err());
        let err = read(&wanted, &answer(61.0, 1)).unwrap_err().to_string();
        assert!(err.contains("no width for 50 Ω"), "{err}");
        assert!(read(&wanted, &json!({})).is_err());
        let given = LineQuestion {
            line: line(true, 0.035),
            ohms: None,
        };
        let own = read(&given, &answer(61.0, 1)).unwrap();
        assert_eq!((own.width_mm, own.ohms), (0.35, 61.0));
    }
}
