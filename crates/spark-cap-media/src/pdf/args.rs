//! Argv builders. Each path stays in its own argument.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

pub(crate) fn arg(value: impl AsRef<OsStr>) -> OsString {
    value.as_ref().to_os_string()
}

pub(crate) fn path_has_percent(path: &Path) -> bool {
    path.as_os_str().to_string_lossy().contains('%')
}

pub(crate) fn pdfunite_args(inputs: &[PathBuf], output: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = inputs.iter().map(arg).collect();
    args.push(arg(output));
    args
}

pub(crate) fn qpdf_args(inputs: &[PathBuf], output: &Path) -> Vec<OsString> {
    let mut args = vec![arg("--empty"), arg("--pages")];
    args.extend(inputs.iter().map(arg));
    args.push(arg("--"));
    args.push(arg(output));
    args
}

pub(crate) fn gs_args(inputs: &[PathBuf], output: &Path) -> Vec<OsString> {
    let mut output_arg = OsString::from("-sOutputFile=");
    output_arg.push(output.as_os_str());
    let mut args = vec![
        arg("-dBATCH"),
        arg("-dNOPAUSE"),
        arg("-dSAFER"),
        arg("-q"),
        arg("-sDEVICE=pdfwrite"),
        output_arg,
        arg("--"),
    ];
    args.extend(inputs.iter().map(arg));
    args
}

#[cfg(target_os = "macos")]
pub(crate) fn join_args(inputs: &[PathBuf], output: &Path) -> Vec<OsString> {
    let mut args = vec![arg("--output"), arg(output)];
    args.extend(inputs.iter().map(arg));
    args
}

pub(crate) fn pdftotext_args(path: &Path) -> Vec<OsString> {
    vec![arg(path), arg("-")]
}

pub(crate) fn mutool_text_args(path: &Path) -> Vec<OsString> {
    vec![
        arg("draw"),
        arg("-F"),
        arg("txt"),
        arg("-o"),
        arg("-"),
        arg(path),
    ]
}

pub(crate) fn pdfinfo_args(path: &Path) -> Vec<OsString> {
    vec![arg(path)]
}

pub(crate) fn qpdf_count_args(path: &Path) -> Vec<OsString> {
    vec![arg("--show-npages"), arg(path)]
}

pub(crate) fn mutool_info_args(path: &Path) -> Vec<OsString> {
    vec![arg("info"), arg(path)]
}

#[cfg(target_os = "macos")]
pub(crate) fn osascript_args(script: &str, paths: &[PathBuf]) -> Vec<OsString> {
    let mut args = vec![
        arg("-l"),
        arg("JavaScript"),
        arg("-e"),
        arg(script),
        arg("--"),
    ];
    args.extend(paths.iter().map(arg));
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_separate_arguments() {
        let inputs = vec![
            PathBuf::from("a; rm -rf /.pdf"),
            PathBuf::from("quote\".pdf"),
        ];
        let output = Path::new("out%.pdf");
        let united = pdfunite_args(&inputs, output);
        assert_eq!(united.len(), 3);
        assert_eq!(united[0], OsString::from("a; rm -rf /.pdf"));
        assert_eq!(united[2], OsString::from("out%.pdf"));
        assert!(path_has_percent(output));
        let ghostscript = gs_args(&inputs, output);
        assert!(ghostscript.iter().any(|arg| arg == "-dSAFER"));
        assert!(
            ghostscript
                .iter()
                .any(|arg| arg == &OsString::from("a; rm -rf /.pdf"))
        );
        let qpdf = qpdf_args(&inputs, Path::new("out.pdf"));
        assert_eq!(qpdf[0], OsString::from("--empty"));
        assert!(qpdf.iter().any(|arg| arg == "--"));
    }
}
