use qrcode::{Color as QrColor, QrCode};

pub fn render_qr_ascii(payload: &str) -> String {
    let Ok(code) = QrCode::new(payload.as_bytes()) else {
        return "Payload exceeds QR code capacity.".to_string();
    };
    let width = code.width();
    let colors = code.to_colors();
    let dark = |x: isize, y: isize| -> bool {
        if x < 0 || y < 0 || x >= width as isize || y >= width as isize {
            return false;
        }
        colors[(y as usize) * width + (x as usize)] == QrColor::Dark
    };
    let mut lines = Vec::new();
    let mut y = -1isize;
    while y <= width as isize {
        let mut line = String::with_capacity(width + 2);
        for x in -1..=width as isize {
            let top = dark(x, y);
            let bot = dark(x, y + 1);
            let ch = match (top, bot) {
                (true, true) => '#',
                (true, false) => '"',
                (false, true) => '.',
                (false, false) => ' ',
            };
            line.push(ch);
            line.push(ch);
        }
        lines.push(line);
        y += 2;
    }
    lines.join("\n")
}

// --- Clean URL & Case helpers ---

pub fn clean_url(url: &str) -> String {
    let Some((base, rest)) = url.split_once('?') else {
        return url.to_string();
    };
    let (query, frag) = match rest.split_once('#') {
        Some((q, f)) => (q, Some(f)),
        None => (rest, None),
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("").to_ascii_lowercase();
            !key.is_empty()
                && !key.starts_with("utm_")
                && !matches!(
                    key.as_str(),
                    "fbclid" | "gclid" | "spm" | "vd_source" | "ref" | "igshid"
                )
        })
        .collect();
    let mut out = base.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}
