#![allow(unused_imports)]
#[allow(unused_imports)]
use super::*;

pub fn image_size(path: &Path) -> Option<(u32, u32)> {
    load_frameworks();
    unsafe {
        let bytes = path.as_os_str().as_encoded_bytes();
        let url = CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            bytes.as_ptr(),
            bytes.len() as isize,
            0,
        );
        if url.is_null() {
            return None;
        }
        let _url = Cf(url);
        let source = CGImageSourceCreateWithURL(url, std::ptr::null());
        if source.is_null() {
            return None;
        }
        let _source = Cf(source);
        let props = CGImageSourceCopyPropertiesAtIndex(source, 0, std::ptr::null());
        if props.is_null() {
            return None;
        }
        let _props = Cf(props);
        let width = dict_u32(props, kCGImagePropertyPixelWidth)?;
        let height = dict_u32(props, kCGImagePropertyPixelHeight)?;
        if width == 0 || height == 0 {
            None
        } else {
            Some((width, height))
        }
    }
}

pub fn pdf_preview(path: &Path, page: u32) -> Option<(u32, u32, String, u32, u32)> {
    run_off_main({
        let path = path.to_path_buf();
        move || pdf_preview_now(&path, page)
    })
    .flatten()
}

pub fn quicklook_png(path: &Path) -> Option<Vec<u8>> {
    run_off_main({
        let path = path.to_path_buf();
        move || quicklook_now(&path)
    })
    .flatten()
}

pub fn media_info(path: &Path) -> Option<(u64, u32, u32)> {
    run_off_main({
        let path = path.to_path_buf();
        move || media_info_now(&path)
    })
    .flatten()
}

pub(super) fn pdf_preview_now(path: &Path, page: u32) -> Option<(u32, u32, String, u32, u32)> {
    load_frameworks();
    let _pool = AutoreleasePool::new()?;
    let count = pdfkit_count(path).or_else(|| cgpdf_count(path))?;
    if count == 0 {
        return None;
    }
    let clamped = if page == 0 { 1 } else { page }.clamp(1, count);
    let dest = cache_path(path, clamped).ok()?;
    if std::fs::metadata(&dest).is_ok() {
        let (width, height) = super::super::png_file_dimensions(&dest).unwrap_or((0, 0));
        return Some((
            clamped,
            count,
            dest.to_string_lossy().into_owned(),
            width,
            height,
        ));
    }
    let bytes = pdfkit_png(path, clamped).or_else(|| cgpdf_png(path, clamped))?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || !atomic_write(&dest, &bytes) {
        return None;
    }
    let (width, height) = png_dimensions(&bytes).unwrap_or((0, 0));
    Some((
        clamped,
        count,
        dest.to_string_lossy().into_owned(),
        width,
        height,
    ))
}

pub(super) fn pdfkit_count(path: &Path) -> Option<u32> {
    let doc = pdf_document(path)?;
    let count = unsafe { msg_usize(doc.0, sel(c"pageCount")) };
    u32::try_from(count).ok().filter(|count| *count > 0)
}

pub(super) fn pdfkit_png(path: &Path, page: u32) -> Option<Vec<u8>> {
    let doc = pdf_document(path)?;
    unsafe {
        let index = usize::try_from(page.saturating_sub(1)).ok()?;
        let pdf_page = msg_usize_obj(doc.0, sel(c"pageAtIndex:"), index);
        if pdf_page.is_null() {
            return None;
        }
        let image = msg_size_isize(
            pdf_page,
            sel(c"thumbnailOfSize:forBox:"),
            CGSize {
                width: 1024.0,
                height: 1024.0,
            },
            0,
        );
        if image.is_null() {
            return None;
        }
        nsimage_png(image)
    }
}

pub(super) fn pdf_document(path: &Path) -> Option<Retained> {
    unsafe {
        let url = file_url(path)?;
        let doc = msg1(
            msg0(class(c"PDFDocument")?, sel(c"alloc")),
            sel(c"initWithURL:"),
            url,
        );
        if doc.is_null() {
            None
        } else {
            Some(Retained(doc))
        }
    }
}

pub(super) fn cgpdf_count(path: &Path) -> Option<u32> {
    let doc = cgpdf_document(path)?;
    let count = unsafe { CGPDFDocumentGetNumberOfPages(doc.0) };
    u32::try_from(count).ok().filter(|count| *count > 0)
}

pub(super) fn cgpdf_png(path: &Path, page: u32) -> Option<Vec<u8>> {
    let doc = cgpdf_document(path)?;
    unsafe {
        let pdf_page = CGPDFDocumentGetPage(doc.0, usize::try_from(page).ok()?);
        if pdf_page.is_null() {
            return None;
        }
        let media = CGPDFPageGetBoxRect(pdf_page, 0);
        if media.size.width < 1.0 || media.size.height < 1.0 {
            return None;
        }
        let edge = media.size.width.max(media.size.height);
        let scale = 1024.0 / edge;
        let pix_w = (media.size.width * scale).round().clamp(1.0, 4096.0) as usize;
        let pix_h = (media.size.height * scale).round().clamp(1.0, 4096.0) as usize;
        let mut pixels = vec![255_u8; pix_w.checked_mul(pix_h)?.checked_mul(4)?];
        let space = CGColorSpaceCreateDeviceRGB();
        if space.is_null() {
            return None;
        }
        let _space = Cf(space);
        let ctx = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            pix_w,
            pix_h,
            8,
            pix_w * 4,
            space,
            1 | (4 << 12),
        );
        if ctx.is_null() {
            return None;
        }
        let _ctx = Cf(ctx);
        let dest = CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize {
                width: pix_w as f64,
                height: pix_h as f64,
            },
        };
        CGContextSetRGBFillColor(ctx, 1.0, 1.0, 1.0, 1.0);
        CGContextFillRect(ctx, dest);
        let transform = CGPDFPageGetDrawingTransform(pdf_page, 0, dest, 0, true);
        CGContextConcatCTM(ctx, transform);
        CGContextDrawPDFPage(ctx, pdf_page);
        let image = CGBitmapContextCreateImage(ctx);
        if image.is_null() {
            return None;
        }
        let _image = Cf(image);
        cgimage_png(image)
    }
}

pub(super) struct PdfDoc(*mut c_void);

impl Drop for PdfDoc {
    fn drop(&mut self) {
        if !(!self.0.is_null()) {
            return;
        }
        unsafe { CGPDFDocumentRelease(self.0) }
    }
}

pub(super) fn cgpdf_document(path: &Path) -> Option<PdfDoc> {
    unsafe {
        let bytes = path.as_os_str().as_encoded_bytes();
        let url = CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            bytes.as_ptr(),
            bytes.len() as isize,
            0,
        );
        if url.is_null() {
            return None;
        }
        let _url = Cf(url);
        let doc = CGPDFDocumentCreateWithURL(url);
        if doc.is_null() {
            None
        } else {
            Some(PdfDoc(doc))
        }
    }
}
