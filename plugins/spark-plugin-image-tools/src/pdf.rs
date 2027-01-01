//! Minimal PDF 1.4 writer for JPEG page images.

const MARGIN_PT: f64 = 36.0;

pub struct PdfPage {
    pub width: u32,
    pub height: u32,
    pub jpeg: Vec<u8>,
}

pub fn build_pdf(pages: &[PdfPage]) -> Vec<u8> {
    let mut objects = Vec::with_capacity(2 + pages.len() * 3);
    objects.push(dict(1, "<< /Type /Catalog /Pages 2 0 R >>"));
    let kids = (0..pages.len())
        .map(|index| format!("{} 0 R", 3 + index * 3))
        .collect::<Vec<_>>()
        .join(" ");
    objects.push(dict(
        2,
        &format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()),
    ));
    for (index, page) in pages.iter().enumerate() {
        let page_id = 3 + index * 3;
        let (page_w, page_h, stream) = page_content(page);
        objects.push(dict(
            page_id,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w} {page_h}] /Contents {} 0 R /Resources << /XObject << /Im0 {} 0 R >> >> >>",
                page_id + 1,
                page_id + 2
            ),
        ));
        objects.push(stream_object(
            page_id + 1,
            &format!("<< /Length {} >>", stream.len()),
            &stream,
        ));
        objects.push(stream_object(
            page_id + 2,
            &format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>",
                page.width, page.height, page.jpeg.len()
            ),
            &page.jpeg,
        ));
    }
    assemble(&objects)
}

fn page_content(page: &PdfPage) -> (i32, i32, Vec<u8>) {
    let (page_w, page_h) = if page.width > page.height {
        (842, 595)
    } else {
        (595, 842)
    };
    let (draw_w, draw_h, origin_x, origin_y) = fit_on_page(
        page.width,
        page.height,
        f64::from(page_w),
        f64::from(page_h),
    );
    let stream = format!(
        "q\n{} 0 0 {} {} {} cm\n/Im0 Do\nQ\n",
        pdf_number(draw_w),
        pdf_number(draw_h),
        pdf_number(origin_x),
        pdf_number(origin_y)
    );
    (page_w, page_h, stream.into_bytes())
}

fn fit_on_page(image_w: u32, image_h: u32, page_w: f64, page_h: f64) -> (f64, f64, f64, f64) {
    let avail_w = (page_w - MARGIN_PT * 2.0).max(1.0);
    let avail_h = (page_h - MARGIN_PT * 2.0).max(1.0);
    let scale = (avail_w / f64::from(image_w.max(1))).min(avail_h / f64::from(image_h.max(1)));
    let draw_w = f64::from(image_w.max(1)) * scale;
    let draw_h = f64::from(image_h.max(1)) * scale;
    (
        draw_w,
        draw_h,
        (page_w - draw_w) / 2.0,
        (page_h - draw_h) / 2.0,
    )
}

fn pdf_number(value: f64) -> String {
    let scaled = (value * 100.0).round() as i64;
    let whole = scaled / 100;
    let frac = scaled.abs() % 100;
    if frac == 0 {
        format!("{whole}")
    } else if frac % 10 == 0 {
        format!("{whole}.{}", frac / 10)
    } else {
        format!("{whole}.{frac:02}")
    }
}

fn dict(id: usize, body: &str) -> Vec<u8> {
    format!("{id} 0 obj\n{body}\nendobj\n").into_bytes()
}

fn stream_object(id: usize, header: &str, data: &[u8]) -> Vec<u8> {
    let mut body = format!("{id} 0 obj\n{header}\nstream\n").into_bytes();
    body.extend_from_slice(data);
    body.extend_from_slice(b"\nendstream\nendobj\n");
    body
}

fn assemble(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut buf = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for object in objects {
        offsets.push(buf.len());
        buf.extend_from_slice(object);
    }
    let xref_at = buf.len();
    let size = objects.len() + 1;
    buf.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets {
        buf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    buf.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n")
            .as_bytes(),
    );
    buf
}
