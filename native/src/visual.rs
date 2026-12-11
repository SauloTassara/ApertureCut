//! Bounded, offline frame retrieval. This is a visual match against a reference
//! in the open sequence, not text-to-video or an index of private folders.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rmcp::{
    RoleServer, ServerHandler,
    model::{CallToolRequestParams, CallToolResponse},
    service::RequestContext,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Cursor;

const SIDE: u32 = 160;
const GRID: usize = 8;
const MAX_SECONDS: f64 = 86_400.0;
const MAX_SAMPLES: usize = 24;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Query {
    reference_seconds: f64,
    sample_seconds: Vec<f64>,
    limit: Option<usize>,
}

pub(crate) fn schema() -> Value {
    let time = json!({"type":"number","minimum":0,"maximum":MAX_SECONDS});
    json!({
        "name":"premiere_visual_search",
        "description":"Compare selected times in the open sequence to one reference time using local thumbnail colour and composition. Not a semantic search. Use times in range, in seconds; no files or frame data are returned. Higher scores are closer.",
        "inputSchema":{"type":"object","properties":{
            "reference_seconds":time,
            "sample_seconds":{"type":"array","items":time,"minItems":1,"maxItems":MAX_SAMPLES,"uniqueItems":true},
            "limit":{"type":"integer","minimum":1,"maximum":MAX_SAMPLES}
        },"required":["reference_seconds","sample_seconds"],"additionalProperties":false},
        "annotations":{"readOnlyHint":true,"destructiveHint":false,"openWorldHint":false}
    })
}

impl Query {
    pub(crate) fn parse(args: Value) -> Result<Self, &'static str> {
        let q: Self = serde_json::from_value(args).map_err(|_| "invalid visual search request")?;
        let is_time = |t: f64| (0.0..=MAX_SECONDS).contains(&t);
        if !is_time(q.reference_seconds)
            || !(1..=MAX_SAMPLES).contains(&q.sample_seconds.len())
            || !(1..=MAX_SAMPLES).contains(&q.limit.unwrap_or(5))
            || q.sample_seconds.iter().enumerate().any(|(k, &t)| {
                !is_time(t) || t == q.reference_seconds || q.sample_seconds[..k].contains(&t)
            })
        {
            return Err(
                "use 1 to 24 distinct sample times, different from the reference, within 0–86400 seconds",
            );
        }
        Ok(q)
    }

    pub(crate) fn in_sequence(&self, sequence: &Value) -> bool {
        // FilmCraft's sequence.inspect duration is in 254016000000 ticks/s.
        sequence["duration"].as_i64().is_some_and(|end| {
            std::iter::once(&self.reference_seconds)
                .chain(&self.sample_seconds)
                .all(|&time| (time * 254_016_000_000.0).round() < end as f64)
        })
    }

    pub(crate) async fn search<H: ServerHandler>(
        self,
        editor: &H,
        ctx: &RequestContext<RoleServer>,
    ) -> Result<Value, &'static str> {
        let reference = frame(editor, ctx, self.reference_seconds).await?;
        let mut scored = Vec::with_capacity(self.sample_seconds.len());
        for &time in &self.sample_seconds {
            let other = frame(editor, ctx, time).await?;
            let difference: u64 = reference
                .iter()
                .zip(other)
                .map(|(&a, b)| u64::from(a.abs_diff(b)))
                .sum();
            scored.push((difference, time));
        }
        scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        let matches = scored.iter().take(self.limit.unwrap_or(5)).map(|&(d,t)| {
            json!({"seconds":t, "similarity":1.0 - d as f64 / (255 * reference.len()) as f64})
        }).collect::<Vec<_>>();
        Ok(
            json!({"mutated":false,"metric":"rgb_grid_8x8","reference_seconds":self.reference_seconds,
            "compared":scored.len(),"matches":matches}),
        )
    }
}

type Thumb = [u8; GRID * GRID * 3];

async fn frame<H: ServerHandler>(
    editor: &H,
    ctx: &RequestContext<RoleServer>,
    time: f64,
) -> Result<Thumb, &'static str> {
    if ctx.ct.is_cancelled() {
        return Err("visual search cancelled");
    }
    let args = json!({"seconds":time,"max_side":SIDE});
    let req = CallToolRequestParams::new("render_frame")
        .with_arguments(args.as_object().cloned().ok_or("invalid frame arguments")?);
    let body = editor
        .call_tool(req, ctx.clone())
        .await
        .map_err(|_| "frame request failed")?;
    let CallToolResponse::Complete(reply) = body else {
        return Err("frame not available");
    };
    if reply.is_error == Some(true) {
        return Err("cannot render frame; check the active sequence, media and sample times");
    }
    let content = serde_json::to_value(&reply.content).map_err(|_| "cannot read rendered frame")?;
    let image = &content[0];
    if image["type"] != "image" || image["mimeType"] != "image/png" {
        return Err("editor did not return a PNG frame");
    }
    let encoded = image["data"]
        .as_str()
        .filter(|s| s.len() <= 262_144)
        .ok_or("invalid frame payload")?;
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| "invalid frame encoding")?;
    grid(&bytes)
}

fn grid(bytes: &[u8]) -> Result<Thumb, &'static str> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_limits(png::Limits { bytes: 1024 * 1024 });
    let mut reader = decoder.read_info().map_err(|_| "invalid frame header")?;
    let meta = reader.info();
    if !(1..=SIDE).contains(&meta.width)
        || !(1..=SIDE).contains(&meta.height)
        || meta.bit_depth != png::BitDepth::Eight
        || !matches!(meta.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
        || meta.animation_control.is_some()
    {
        return Err("unsupported thumbnail encoding");
    }
    let mut pixels = vec![0; reader.output_buffer_size().ok_or("frame too large")?];
    let out = reader
        .next_frame(&mut pixels)
        .map_err(|_| "invalid frame data")?;
    let (w, h) = (out.width as usize, out.height as usize);
    let channels = out.color_type.samples();
    let mut result = [0; GRID * GRID * 3];
    for by in 0..GRID {
        let y0 = by * h / GRID;
        let y1 = ((by + 1) * h / GRID).max(y0 + 1);
        for bx in 0..GRID {
            let x0 = bx * w / GRID;
            let x1 = ((bx + 1) * w / GRID).max(x0 + 1);
            let mut sums = [0_usize; 3];
            for y in y0..y1 {
                for x in x0..x1 {
                    let start = (y * w + x) * channels;
                    for c in 0..3 {
                        sums[c] += usize::from(pixels[start + c]);
                    }
                }
            }
            for c in 0..3 {
                result[(by * GRID + bx) * 3 + c] = (sums[c] / ((x1 - x0) * (y1 - y0))) as u8;
            }
        }
    }
    Ok(result)
}
