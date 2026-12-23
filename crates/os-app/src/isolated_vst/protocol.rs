use os_engine::TransportInfo;
use os_host::{ParamEvent, ParamInfo};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, Read, Write};

pub(super) const N: usize = 128;
pub(super) type Automation = (u32, u32, f64);
pub(super) type Midi = (u32, [u8; 3]);

#[derive(Serialize, Deserialize)]
pub(super) enum Request {
    Info,
    Activate(u32),
    Save,
    Load,
    Open(usize, f32),
    Close,
    Resize(u32, u32),
    Poll(u64),
    Set(u32, f64),
    Text(u32, f64),
    Reset,
    Offline(bool),
    Audio {
        song: Option<TransportInfo>,
        params: Vec<Automation>,
        keyed: bool,
        midi: Vec<Midi>,
        capture_midi: bool,
    },
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Reply {
    pub error: Option<String>,
    pub latency: u32,
    pub editor: bool,
    pub size: Option<(u32, u32)>,
    pub text: Option<String>,
    pub revision: u64,
    pub params: Option<Vec<(ParamInfo, f64)>>,
    pub events: Vec<ParamEvent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub midi: Vec<Midi>,
}

const MAX_HEADER: usize = 32 * 1024 * 1024;
const MAX_DATA: usize = 128 * 1024 * 1024;

pub(super) fn write<T: Serialize>(out: &mut impl Write, header: &T, data: &[u8]) -> io::Result<()> {
    let json = serde_json::to_vec(header)?;
    if json.len() > MAX_HEADER || data.len() > MAX_DATA {
        return Err(io::Error::other("VST3 worker packet too large"));
    }
    out.write_all(&(json.len() as u32).to_le_bytes())?;
    out.write_all(&(data.len() as u32).to_le_bytes())?;
    out.write_all(&json)?;
    out.write_all(data)?;
    out.flush()
}
pub(super) fn read<T: DeserializeOwned>(input: &mut impl Read) -> io::Result<(T, Vec<u8>)> {
    let mut size = [0; 8];
    input.read_exact(&mut size)?;
    let header = u32::from_le_bytes(size[..4].try_into().unwrap()) as usize;
    let payload = u32::from_le_bytes(size[4..].try_into().unwrap()) as usize;
    if header > MAX_HEADER || payload > MAX_DATA {
        return Err(io::Error::other("Invalid VST3 worker packet"));
    }
    let mut bytes = vec![0; header];
    input.read_exact(&mut bytes)?;
    let message = serde_json::from_slice(&bytes)?;
    bytes.resize(payload, 0);
    input.read_exact(&mut bytes)?;
    Ok((message, bytes))
}
