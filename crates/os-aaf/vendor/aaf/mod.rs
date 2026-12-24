mod classes;
mod ids;
pub mod linked_audio;
pub mod preview;
pub mod properties;
mod read;
mod store;
pub mod turnover;

#[derive(Clone, Copy, Debug)]
pub struct ReadOptions {
    /// Interpret a source clip's start using its target slot's edit rate.
    pub source_slot_rate: bool,
    /// Use the referenced mob name when the clip has no explicit name.
    pub infer_clip_name: bool,
    /// Decode percent escapes in relative network locators.
    pub decode_relative_locator: bool,
    /// Report selector and nested-scope flattening.
    pub report_flattening: bool,
}
impl Default for ReadOptions {
    fn default() -> Self {
        Self { source_slot_rate: true, infer_clip_name: true, decode_relative_locator: true, report_flattening: true }
    }
}
/// File source referenced by an edit. The UMID is in SMPTE ST 330 wire order
/// for comparison with an MXF file package. The slot addresses the source within the AAF.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileReference {
    /// Full file-package UMID, including the instance bytes.
    pub file_package_umid: [u8; 32],
    /// Slot within the file SourceMob, distinct from the master slot and physical channel.
    pub source_slot: u32,
}
