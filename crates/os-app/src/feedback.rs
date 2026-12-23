//! User-requested copy of the build and platform details in About.
pub const COPY_DETAILS: &str = "Copy build and system details";
pub const COPY_DETAILS_VISIBILITY: &str = "visible_about-copy-system-details";

pub fn copy_details() -> bool {
    let details = format!(
        "ML Studio version {} (build {})\nPlatform: {} ({})",
        crate::updates::display_version(),
        crate::updates::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    crate::dialog::text::clipboard_set(&details)
}
