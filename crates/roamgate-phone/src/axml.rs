//! Android's binary XML (the compiled `AndroidManifest.xml` of an APK):
//! a string pool, a resource map giving the `android:` attributes their
//! ids, and the elements with their typed attributes. Only what reading a
//! manifest needs: elements in document order with their attributes.

/// An attribute as the manifest holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    /// Its name (may be empty in a shrunk manifest: then the id says).
    pub name: String,
    /// Its resource id (`android:versionCode` is 0x0101021b), 0 for none.
    pub id: u32,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Int(i64),
    Bool(bool),
    /// A reference to a resource, or a type this reader does not read.
    Other,
}

/// An element's start or end, in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Start {
        name: String,
        attributes: Vec<Attribute>,
    },
    End {
        name: String,
    },
}

const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_XML_TYPE: u16 = 0x0003;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;
const UTF8_FLAG: u32 = 1 << 8;
const NO_INDEX: u32 = u32::MAX;

const TYPE_STRING: u8 = 0x03;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_HEX: u8 = 0x11;
const TYPE_INT_BOOLEAN: u8 = 0x12;

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, String> {
    bytes
        .get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| "the manifest is cut short".to_owned())
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32, String> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| "the manifest is cut short".to_owned())
}

/// The string pool's strings.
fn string_pool(chunk: &[u8]) -> Result<Vec<String>, String> {
    let header_size = u16_at(chunk, 2)? as usize;
    let count = u32_at(chunk, 8)? as usize;
    let flags = u32_at(chunk, 16)?;
    let strings_start = u32_at(chunk, 20)? as usize;
    if count > chunk.len() / 4 {
        return Err("the manifest's string pool is invalid".into());
    }
    let mut out = Vec::with_capacity(count);
    for index in 0..count {
        let offset = u32_at(chunk, header_size + index * 4)? as usize;
        let at = strings_start + offset;
        out.push(if flags & UTF8_FLAG != 0 {
            utf8_string(chunk, at)?
        } else {
            utf16_string(chunk, at)?
        });
    }
    Ok(out)
}

fn utf8_length(chunk: &[u8], at: &mut usize) -> Result<usize, String> {
    let first = *chunk.get(*at).ok_or("the manifest is cut short")? as usize;
    *at += 1;
    if first & 0x80 == 0 {
        return Ok(first);
    }
    let second = *chunk.get(*at).ok_or("the manifest is cut short")? as usize;
    *at += 1;
    Ok(((first & 0x7f) << 8) | second)
}

fn utf8_string(chunk: &[u8], mut at: usize) -> Result<String, String> {
    let _chars = utf8_length(chunk, &mut at)?;
    let bytes = utf8_length(chunk, &mut at)?;
    let raw = chunk
        .get(at..at + bytes)
        .ok_or("the manifest is cut short")?;
    Ok(String::from_utf8_lossy(raw).into_owned())
}

fn utf16_string(chunk: &[u8], mut at: usize) -> Result<String, String> {
    let mut length = u16_at(chunk, at)? as usize;
    at += 2;
    if length & 0x8000 != 0 {
        length = ((length & 0x7fff) << 16) | u16_at(chunk, at)? as usize;
        at += 2;
    }
    let units = (0..length)
        .map(|i| u16_at(chunk, at + i * 2))
        .collect::<Result<Vec<u16>, String>>()?;
    Ok(String::from_utf16_lossy(&units))
}

/// The document's elements, in order.
pub fn parse(bytes: &[u8]) -> Result<Vec<Node>, String> {
    if u16_at(bytes, 0)? != RES_XML_TYPE {
        return Err("AndroidManifest.xml is not Android's binary XML".into());
    }
    let header_size = u16_at(bytes, 2)? as usize;
    let total = (u32_at(bytes, 4)? as usize).min(bytes.len());
    let mut strings: Vec<String> = Vec::new();
    let mut ids: Vec<u32> = Vec::new();
    let mut nodes = Vec::new();
    let mut at = header_size;
    let string = |strings: &Vec<String>, index: u32| -> String {
        if index == NO_INDEX {
            return String::new();
        }
        strings.get(index as usize).cloned().unwrap_or_default()
    };
    while at + 8 <= total {
        let kind = u16_at(bytes, at)?;
        let chunk_header = u16_at(bytes, at + 2)? as usize;
        let size = u32_at(bytes, at + 4)? as usize;
        if size < 8 || at + size > total {
            return Err("the manifest has an invalid chunk".into());
        }
        let chunk = &bytes[at..at + size];
        match kind {
            RES_STRING_POOL_TYPE => strings = string_pool(chunk)?,
            RES_XML_RESOURCE_MAP_TYPE => {
                ids = (chunk_header..size)
                    .step_by(4)
                    .filter(|offset| offset + 4 <= size)
                    .map(|offset| u32_at(chunk, offset))
                    .collect::<Result<_, _>>()?;
            }
            RES_XML_START_ELEMENT_TYPE => {
                let ext = chunk_header;
                let name = string(&strings, u32_at(chunk, ext + 4)?);
                let attribute_start = u16_at(chunk, ext + 8)? as usize;
                let attribute_size = u16_at(chunk, ext + 10)? as usize;
                let count = u16_at(chunk, ext + 12)? as usize;
                let mut attributes = Vec::with_capacity(count);
                for index in 0..count {
                    let base = ext + attribute_start + index * attribute_size.max(20);
                    let name_index = u32_at(chunk, base + 4)?;
                    let raw = u32_at(chunk, base + 8)?;
                    let data_type = *chunk.get(base + 15).ok_or("the manifest is cut short")?;
                    let data = u32_at(chunk, base + 16)?;
                    let value = match data_type {
                        TYPE_STRING => {
                            Value::Text(string(&strings, if raw != NO_INDEX { raw } else { data }))
                        }
                        TYPE_INT_DEC | TYPE_INT_HEX => Value::Int(data as i64),
                        TYPE_INT_BOOLEAN => Value::Bool(data != 0),
                        _ if raw != NO_INDEX => Value::Text(string(&strings, raw)),
                        _ => Value::Other,
                    };
                    attributes.push(Attribute {
                        name: string(&strings, name_index),
                        id: ids.get(name_index as usize).copied().unwrap_or(0),
                        value,
                    });
                }
                nodes.push(Node::Start { name, attributes });
            }
            RES_XML_END_ELEMENT_TYPE => {
                let name = string(&strings, u32_at(chunk, chunk_header + 4)?);
                nodes.push(Node::End { name });
            }
            _ => {}
        }
        at += size;
    }
    Ok(nodes)
}

/// Writes binary XML: what the tests and the parity fixtures build their
/// APKs with.
pub mod encode {
    /// An attribute to write: its name, its `android:` resource id (0 for
    /// none, as `package`), and its value.
    pub enum Attr<'a> {
        Text(&'a str, u32, &'a str),
        Int(&'a str, u32, i64),
    }

    /// An element: start (name, attributes) or end (name).
    pub enum Item<'a> {
        Start(&'a str, Vec<Attr<'a>>),
        End(&'a str),
    }

    fn push_u16(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn push_u32(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    /// The document of `items`, its strings in UTF-16.
    pub fn document(items: &[Item]) -> Vec<u8> {
        // The attributes with ids first, as aapt orders them for the map.
        let mut strings: Vec<String> = Vec::new();
        let mut ids: Vec<u32> = Vec::new();
        for item in items {
            if let Item::Start(_, attrs) = item {
                for attr in attrs {
                    let (name, id) = match attr {
                        Attr::Text(name, id, _) | Attr::Int(name, id, _) => (*name, *id),
                    };
                    if id != 0 && !strings.iter().any(|s| s == name) {
                        strings.push(name.to_owned());
                        ids.push(id);
                    }
                }
            }
        }
        fn index(text: &str, strings: &mut Vec<String>) -> u32 {
            match strings.iter().position(|s| s == text) {
                Some(at) => at as u32,
                None => {
                    strings.push(text.to_owned());
                    (strings.len() - 1) as u32
                }
            }
        }
        let mut body = Vec::new();
        for item in items {
            match item {
                Item::Start(name, attrs) => {
                    let name = index(name, &mut strings);
                    let mut chunk = Vec::new();
                    push_u16(&mut chunk, 0x0102);
                    push_u16(&mut chunk, 16);
                    push_u32(&mut chunk, (16 + 20 + attrs.len() * 20) as u32);
                    push_u32(&mut chunk, 1);
                    push_u32(&mut chunk, u32::MAX);
                    push_u32(&mut chunk, u32::MAX);
                    push_u32(&mut chunk, name);
                    push_u16(&mut chunk, 20);
                    push_u16(&mut chunk, 20);
                    push_u16(&mut chunk, attrs.len() as u16);
                    push_u16(&mut chunk, 0);
                    push_u16(&mut chunk, 0);
                    push_u16(&mut chunk, 0);
                    for attr in attrs {
                        let (attr_name, raw, kind, data) = match attr {
                            Attr::Text(n, _, value) => {
                                let at = index(value, &mut strings);
                                (*n, at, 0x03u8, at)
                            }
                            Attr::Int(n, _, value) => (*n, u32::MAX, 0x10u8, *value as u32),
                        };
                        let attr_name = index(attr_name, &mut strings);
                        push_u32(&mut chunk, u32::MAX);
                        push_u32(&mut chunk, attr_name);
                        push_u32(&mut chunk, raw);
                        push_u16(&mut chunk, 8);
                        chunk.push(0);
                        chunk.push(kind);
                        push_u32(&mut chunk, data);
                    }
                    body.extend(chunk);
                }
                Item::End(name) => {
                    let name = index(name, &mut strings);
                    push_u16(&mut body, 0x0103);
                    push_u16(&mut body, 16);
                    push_u32(&mut body, 24);
                    push_u32(&mut body, 1);
                    push_u32(&mut body, u32::MAX);
                    push_u32(&mut body, u32::MAX);
                    push_u32(&mut body, name);
                }
            }
        }
        let mut data = Vec::new();
        let mut offsets = Vec::new();
        for text in &strings {
            offsets.push(data.len() as u32);
            let units: Vec<u16> = text.encode_utf16().collect();
            push_u16(&mut data, units.len() as u16);
            for unit in units {
                push_u16(&mut data, unit);
            }
            push_u16(&mut data, 0);
        }
        while data.len() % 4 != 0 {
            data.push(0);
        }
        let mut pool = Vec::new();
        let strings_start = 28 + offsets.len() * 4;
        push_u16(&mut pool, 0x0001);
        push_u16(&mut pool, 28);
        push_u32(&mut pool, (strings_start + data.len()) as u32);
        push_u32(&mut pool, offsets.len() as u32);
        push_u32(&mut pool, 0);
        push_u32(&mut pool, 0);
        push_u32(&mut pool, strings_start as u32);
        push_u32(&mut pool, 0);
        for offset in offsets {
            push_u32(&mut pool, offset);
        }
        pool.extend(data);
        let mut map = Vec::new();
        push_u16(&mut map, 0x0180);
        push_u16(&mut map, 8);
        push_u32(&mut map, (8 + ids.len() * 4) as u32);
        for id in ids {
            push_u32(&mut map, id);
        }
        let mut out = Vec::new();
        push_u16(&mut out, 0x0003);
        push_u16(&mut out, 8);
        push_u32(&mut out, (8 + pool.len() + map.len() + body.len()) as u32);
        out.extend(pool);
        out.extend(map);
        out.extend(body);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::encode::{Attr, Item, document};
    use super::*;

    #[test]
    fn reads_back_what_it_writes() {
        let bytes = document(&[
            Item::Start(
                "manifest",
                vec![
                    Attr::Int("versionCode", 0x0101021b, 12),
                    Attr::Text("versionName", 0x0101021c, "1.2"),
                    Attr::Text("package", 0, "net.example.app"),
                ],
            ),
            Item::End("manifest"),
        ]);
        let nodes = parse(&bytes).unwrap();
        assert_eq!(nodes.len(), 2);
        let Node::Start { name, attributes } = &nodes[0] else {
            panic!("a start");
        };
        assert_eq!(name, "manifest");
        assert_eq!(attributes[0].id, 0x0101021b);
        assert_eq!(attributes[0].value, Value::Int(12));
        assert_eq!(attributes[1].value, Value::Text("1.2".into()));
        assert_eq!(attributes[2].name, "package");
        assert_eq!(attributes[2].id, 0);
        assert_eq!(attributes[2].value, Value::Text("net.example.app".into()));
    }

    #[test]
    fn refuses_text_xml_and_cut_files() {
        assert!(parse(b"<manifest/>").is_err());
        let bytes = document(&[Item::Start("manifest", vec![]), Item::End("manifest")]);
        assert!(parse(&bytes[..bytes.len() - 30]).is_err() || parse(&bytes[..12]).is_err());
        assert!(parse(&bytes[..3]).is_err());
    }
}
