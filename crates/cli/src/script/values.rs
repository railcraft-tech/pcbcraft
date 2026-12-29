//! The `Artifact` and `Image` types in scripts.

use std::rc::Rc;
use std::sync::Arc;

use pcbcraft_application::geometry::point_from_json;
use pcbcraft_application::overlay::{mark_from_json, shape_keys};
use pcbcraft_domain::geometry::{PixelFrame, Point};
use pcbcraft_domain::overlay::{Mark, MARK_KINDS, STYLE_KEYS};
use pcbcraft_render::{overlay_png, paint_marks, pixel_frame, png_size, shrink_png};
use rhai::{Blob, Dynamic, Map, INT};

use crate::commands::output::{write_file, wrote, Artifact, MediaType, Target};

use super::api::Registrar;
use super::{convert, fail, file_name, Fallible, Session};

pub fn register(registrar: &mut Registrar, session: &Rc<Session>) {
    registrar.type_::<Artifact>("Artifact");
    registrar.getter("Artifact", "name", |artifact: &mut Artifact| {
        artifact.name.clone()
    });
    registrar.getter("Artifact", "media_type", |artifact: &mut Artifact| {
        artifact.media.label().to_string()
    });
    registrar.getter("Artifact", "size", |artifact: &mut Artifact| {
        artifact.bytes.len() as INT
    });
    registrar.method(
        "Artifact",
        "text",
        |artifact: &mut Artifact| -> Fallible<String> {
            artifact.text().map(str::to_string).ok_or_else(|| {
                fail(format!(
                    "{} is {}, not text",
                    artifact.name,
                    artifact.media.label()
                ))
            })
        },
    );
    registrar.method("Artifact", "bytes", |artifact: &mut Artifact| -> Blob {
        artifact.bytes.to_vec()
    });
    let saver = Rc::clone(session);
    registrar.method(
        "Artifact",
        "save",
        move |artifact: &mut Artifact, path: &str| -> Fallible<String> {
            save(&saver, artifact, path)
        },
    );
    registrar.method(
        "Artifact",
        "rename",
        |artifact: &mut Artifact, name: &str| -> Artifact {
            Artifact {
                name: file_name(name),
                media: MediaType::of_extension(name).unwrap_or(artifact.media),
                ..artifact.clone()
            }
        },
    );
    let maker = Rc::clone(session);
    registrar.function("artifact", move |name: &str, text: &str| {
        new_artifact(&maker, name, text.as_bytes().to_vec())
    });
    let maker = Rc::clone(session);
    registrar.function("artifact", move |name: &str, bytes: Blob| {
        new_artifact(&maker, name, bytes)
    });
    register_image(registrar, session);
}

fn new_artifact(session: &Session, name: &str, bytes: Vec<u8>) -> Fallible<Artifact> {
    session.charge(bytes.len()).map_err(fail)?;
    Ok(Artifact {
        name: file_name(name),
        media: MediaType::of_name(name),
        bytes: Arc::from(bytes),
        frame: None,
    })
}

/// Write `artifact` relative to the project directory and return the absolute path.
fn save(session: &Session, artifact: &Artifact, path: &str) -> Fallible<String> {
    let path = session.path_to_write(path).map_err(fail)?;
    write_file(artifact, &Target::Given(path.clone())).map_err(|err| fail(format!("{err:#}")))?;
    session.note(&wrote(&path));
    Ok(path.display().to_string())
}

/// A PNG of the board with marks drawn on it. The marks are painted when the
/// image is saved, emitted, or passed to a tool.
#[derive(Debug, Clone)]
pub struct Image {
    pub artifact: Artifact,
    pub marks: Vec<Mark>,
}

impl Image {
    pub fn new(artifact: Artifact) -> Self {
        Self {
            artifact,
            marks: Vec::new(),
        }
    }

    /// The PNG with every mark painted.
    pub fn painted(&self) -> Result<Artifact, String> {
        if self.marks.is_empty() {
            return Ok(self.artifact.clone());
        }
        let bytes = paint_marks(
            &self.artifact.bytes,
            self.artifact.frame.as_ref(),
            &self.marks,
        )
        .map_err(|err| format!("{err:#}"))?;
        Ok(Artifact {
            bytes: Arc::from(bytes),
            ..self.artifact.clone()
        })
    }

    /// The board frame, or one where a position is a pixel.
    fn frame(&self) -> Result<PixelFrame, String> {
        match self.artifact.frame {
            Some(frame) => Ok(frame),
            None => png_size(&self.artifact.bytes)
                .map(|(width, height)| pixel_frame(width, height))
                .map_err(|err| format!("{err:#}")),
        }
    }

    fn add(&mut self, kind: &str, shape: &[(&str, Dynamic)], style: Option<Map>) -> Fallible<()> {
        let mut object = serde_json::Map::new();
        if let Some(style) = style {
            for key in style.keys() {
                if !STYLE_KEYS.contains(&key.as_str()) {
                    return Err(fail(format!(
                        "{key} is not a style key. Style keys: {}",
                        STYLE_KEYS.join(", ")
                    )));
                }
            }
            if let serde_json::Value::Object(style) =
                convert::to_json(&style.into()).map_err(fail)?
            {
                object = style;
            }
        }
        object.insert("kind".into(), kind.into());
        for (key, value) in shape {
            object.insert((*key).into(), convert::to_json(value).map_err(fail)?);
        }
        self.draw(&serde_json::Value::Object(object))
    }

    fn draw(&mut self, mark: &serde_json::Value) -> Fallible<()> {
        self.marks.push(mark_from_json(mark).map_err(fail)?);
        Ok(())
    }

    /// Lay `other`, marks included, over this picture at `opacity`, aligned by
    /// the frames. This picture's own marks stay on top.
    pub fn overlay(&mut self, other: &Image, opacity: f64) -> Result<(), String> {
        let frame = self.frame()?;
        let top = other.painted()?;
        let bytes = overlay_png(
            &self.artifact.bytes,
            &frame,
            &top.bytes,
            &other.frame()?,
            opacity as f32,
        )
        .map_err(|err| format!("{err:#}"))?;
        self.artifact.bytes = Arc::from(bytes);
        Ok(())
    }

    /// Shrink the picture so its longer side is at most `max_side`. The marks
    /// are kept and painted later at the new size, so pixel widths and text
    /// sizes stay as written. An image without a board frame gets one in its
    /// original pixels, so positions keep their meaning.
    pub fn scale(&mut self, max_side: u32) -> Result<(), String> {
        let frame = self.frame()?;
        let (bytes, factor) =
            shrink_png(&self.artifact.bytes, max_side).map_err(|err| format!("{err:#}"))?;
        if factor == 1.0 {
            return Ok(());
        }
        let (width, height) = png_size(&bytes).map_err(|err| format!("{err:#}"))?;
        self.artifact.bytes = Arc::from(bytes);
        self.artifact.frame = Some(PixelFrame {
            px_per_mm: frame.px_per_mm * factor,
            width,
            height,
            ..frame
        });
        Ok(())
    }
}

fn point(value: Dynamic) -> Fallible<Point> {
    let json = convert::to_json(&value).map_err(fail)?;
    point_from_json(&json).map_err(|_| fail("a point is [x, y] or #{ x, y }"))
}

fn point_value(x: f64, y: f64) -> rhai::Array {
    vec![x.into(), y.into()]
}

pub fn register_image(registrar: &mut Registrar, session: &Rc<Session>) {
    registrar.type_::<Image>("Image");
    for kind in MARK_KINDS {
        match shape_keys(kind) {
            [first] => {
                registrar.method("Image", kind, move |image: &mut Image, a: Dynamic| {
                    image.add(kind, &[(first, a)], None)
                });
                registrar.method(
                    "Image",
                    kind,
                    move |image: &mut Image, a: Dynamic, style: Map| {
                        image.add(kind, &[(first, a)], Some(style))
                    },
                );
            }
            [first, second] => {
                registrar.method(
                    "Image",
                    kind,
                    move |image: &mut Image, a: Dynamic, b: Dynamic| {
                        image.add(kind, &[(first, a), (second, b)], None)
                    },
                );
                registrar.method(
                    "Image",
                    kind,
                    move |image: &mut Image, a: Dynamic, b: Dynamic, style: Map| {
                        image.add(kind, &[(first, a), (second, b)], Some(style))
                    },
                );
            }
            keys => unreachable!("{kind} takes {keys:?}"),
        }
    }
    registrar.method("Image", "draw", |image: &mut Image, mark: Map| {
        image.draw(&convert::to_json(&mark.into()).map_err(fail)?)
    });
    registrar.getter("Image", "width", |image: &mut Image| -> Fallible<INT> {
        Ok(image.frame().map_err(fail)?.width.into())
    });
    registrar.getter("Image", "height", |image: &mut Image| -> Fallible<INT> {
        Ok(image.frame().map_err(fail)?.height.into())
    });
    registrar.getter("Image", "frame", |image: &mut Image| -> Dynamic {
        match image.artifact.frame {
            None => Dynamic::UNIT,
            Some(frame) => {
                let mut map = Map::new();
                map.insert(
                    "origin".into(),
                    point_value(frame.origin.x, frame.origin.y).into(),
                );
                let scale = format!("px_per_{}", frame.unit.as_str());
                map.insert(scale.into(), frame.px_per_mm.into());
                map.insert("width".into(), INT::from(frame.width).into());
                map.insert("height".into(), INT::from(frame.height).into());
                map.insert("mirror_x".into(), frame.mirror_x.into());
                map.into()
            }
        }
    });
    registrar.method(
        "Image",
        "to_px",
        |image: &mut Image, at: Dynamic| -> Fallible<rhai::Array> {
            let (x, y) = image.frame().map_err(fail)?.to_px(point(at)?);
            Ok(point_value(x, y))
        },
    );
    registrar.method(
        "Image",
        "to_mm",
        |image: &mut Image, at: Dynamic| -> Fallible<rhai::Array> {
            let at = point(at)?;
            let mm = image.frame().map_err(fail)?.to_mm(at.x, at.y);
            Ok(point_value(mm.x, mm.y))
        },
    );
    registrar.method("Image", "overlay", |image: &mut Image, other: Image| {
        image.overlay(&other, 0.5).map_err(fail)
    });
    registrar.method(
        "Image",
        "overlay",
        |image: &mut Image, other: Image, opacity: Dynamic| -> Fallible<()> {
            let opacity = opacity
                .as_float()
                .or_else(|_| opacity.as_int().map(|n| n as rhai::FLOAT))
                .ok()
                .filter(|opacity| (0.0..=1.0).contains(opacity))
                .ok_or_else(|| fail("opacity is a number from 0 to 1"))?;
            image.overlay(&other, opacity).map_err(fail)
        },
    );
    registrar.method(
        "Image",
        "scale",
        |image: &mut Image, max_side: INT| -> Fallible<()> {
            let max_side = u32::try_from(max_side)
                .ok()
                .filter(|side| *side >= 16)
                .ok_or_else(|| fail("scale takes at least 16 pixels"))?;
            image.scale(max_side).map_err(fail)
        },
    );
    let saver = Rc::clone(session);
    registrar.method("Image", "save", move |image: &mut Image, path: &str| {
        save(&saver, &image.painted().map_err(fail)?, path)
    });
    registrar.method(
        "Image",
        "artifact",
        |image: &mut Image| -> Fallible<Artifact> { image.painted().map_err(fail) },
    );
    let reader = Rc::clone(session);
    registrar.function("read_image", move |path: &str| -> Fallible<Image> {
        let full = reader.path_to_read(path).map_err(fail)?;
        let bytes =
            std::fs::read(&full).map_err(|err| fail(format!("{}: {err}", full.display())))?;
        png_size(&bytes).map_err(|err| fail(format!("{}: {err:#}", full.display())))?;
        let name = full
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "image.png".into());
        Ok(Image::new(Artifact {
            name,
            media: MediaType::Png,
            bytes: Arc::from(bytes),
            frame: None,
        }))
    });
}
