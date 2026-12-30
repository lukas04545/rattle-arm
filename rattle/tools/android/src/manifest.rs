// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! `AndroidManifest.xml` in the binary form that Android reads.
//!
//! An attribute goes by its number, which `resource_map` gives for the first strings of the pool.

/// What an app says of itself.
pub struct Manifest {
    pub id: String,
    pub label: String,
    pub version_code: u32,
    pub version_name: String,
    pub is_debuggable: bool,
    pub permissions: Vec<String>,
}

pub const MIN_SDK: u32 = 24;
pub const TARGET_SDK: u32 = 35;

const ANDROID: &str = "http://schemas.android.com/apk/res/android";
/// `@android:style/Theme.NoTitleBar.Fullscreen`
const THEME: u32 = 0x0103_0007;
/// Every change that would otherwise start the activity again, such as a rotation.
const CONFIG_CHANGES: u32 = 0x7ff8;

/// In the order of their numbers, as Android's lookup needs.
const ATTRIBUTES: [(&str, u32); 15] = [
    ("theme", 0x0101_0000),
    ("label", 0x0101_0001),
    ("name", 0x0101_0003),
    ("hasCode", 0x0101_000c),
    ("debuggable", 0x0101_000f),
    ("exported", 0x0101_0010),
    ("configChanges", 0x0101_001f),
    ("value", 0x0101_0024),
    ("minSdkVersion", 0x0101_020c),
    ("versionCode", 0x0101_021b),
    ("versionName", 0x0101_021c),
    ("targetSdkVersion", 0x0101_0270),
    ("extractNativeLibs", 0x0101_04ea),
    ("compileSdkVersion", 0x0101_0572),
    ("compileSdkVersionCodename", 0x0101_0573),
];

enum Value<'a> {
    Text(&'a str),
    Number(u32),
    Flags(u32),
    Bool(bool),
    Reference(u32),
}

const NO_STRING: u32 = u32::MAX;

struct Writer {
    strings: Vec<String>,
    body: Vec<u8>,
}

impl Writer {
    fn string(&mut self, text: &str) -> u32 {
        // The first ones are the attributes' names, which mustn't stand for other text.
        let found = self.strings.iter().skip(ATTRIBUTES.len()).position(|it| it == text);
        let index = found.unwrap_or_else(|| {
            self.strings.push(text.to_string());
            self.strings.len() - 1 - ATTRIBUTES.len()
        });
        (index + ATTRIBUTES.len()) as u32
    }

    fn words(&mut self, words: &[u32]) {
        self.body.extend(words.iter().flat_map(|it| it.to_le_bytes()));
    }

    /// A node's header. The size counts all of it.
    fn node(&mut self, kind: u16, size: u32) {
        self.body.extend(kind.to_le_bytes());
        self.body.extend(16u16.to_le_bytes());
        self.words(&[size, 1, NO_STRING]);
    }

    fn namespace(&mut self, kind: u16) {
        let (prefix, uri) = (self.string("android"), self.string(ANDROID));
        self.node(kind, 24);
        self.words(&[prefix, uri]);
    }

    /// `inside` writes the element's children. Attributes have to be in the order of their numbers.
    fn element(&mut self, name: &str, attributes: &[(&str, Value)], inside: impl FnOnce(&mut Self)) {
        let own = self.string(name);
        let android = self.string(ANDROID);
        self.node(0x0102, 36 + 20 * attributes.len() as u32);
        self.words(&[NO_STRING, own, 20 << 16 | 20, attributes.len() as u32, 0]);
        for (attribute, value) in attributes {
            let known = ATTRIBUTES.iter().position(|it| it.0 == *attribute);
            let (space, key) = match known {
                Some(index) => (android, index as u32),
                None => (NO_STRING, self.string(attribute)),
            };
            let (raw, kind, data) = match value {
                Value::Text(text) => {
                    let index = self.string(text);
                    (index, 0x03, index)
                }
                Value::Number(n) => (NO_STRING, 0x10, *n),
                Value::Flags(n) => (NO_STRING, 0x11, *n),
                Value::Bool(is_set) => (NO_STRING, 0x12, if *is_set { u32::MAX } else { 0 }),
                Value::Reference(id) => (NO_STRING, 0x01, *id),
            };
            self.words(&[space, key, raw, kind << 24 | 8, data]);
        }
        inside(self);
        self.node(0x0103, 24);
        self.words(&[NO_STRING, own]);
    }

    fn finish(self) -> Vec<u8> {
        let mut data = Vec::new();
        let mut offsets = Vec::new();
        for text in &self.strings {
            offsets.push(data.len() as u32);
            let units: Vec<u16> = text.encode_utf16().collect();
            data.extend((units.len() as u16).to_le_bytes());
            data.extend(units.iter().flat_map(|it| it.to_le_bytes()));
            data.extend([0, 0]);
        }
        data.resize(data.len().next_multiple_of(4), 0);

        let start = 28 + 4 * offsets.len() as u32;
        let pool = Writer::chunk(
            0x0001,
            28,
            &[offsets.len() as u32, 0, 0, start, 0],
            offsets.iter().flat_map(|it| it.to_le_bytes()).chain(data).collect(),
        );
        let numbers = ATTRIBUTES.iter().flat_map(|it| it.1.to_le_bytes()).collect();
        let map = Writer::chunk(0x0180, 8, &[], numbers);
        Writer::chunk(0x0003, 8, &[], [pool, map, self.body].concat())
    }

    fn chunk(kind: u16, header: u16, fields: &[u32], body: Vec<u8>) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(kind.to_le_bytes());
        out.extend(header.to_le_bytes());
        out.extend((header as u32 + body.len() as u32).to_le_bytes());
        out.extend(fields.iter().flat_map(|it| it.to_le_bytes()));
        out.extend(body);
        out
    }
}

impl Manifest {
    pub fn encode(&self) -> Vec<u8> {
        use Value::*;
        let strings = ATTRIBUTES.iter().map(|it| it.0.to_string()).collect();
        let mut out = Writer { strings, body: Vec::new() };
        out.namespace(0x0100);
        let package = [
            ("versionCode", Number(self.version_code)),
            ("versionName", Text(&self.version_name)),
            ("compileSdkVersion", Number(TARGET_SDK)),
            ("package", Text(&self.id)),
        ];
        out.element("manifest", &package, |out| {
            let versions = [("minSdkVersion", Number(MIN_SDK)), ("targetSdkVersion", Number(TARGET_SDK))];
            out.element("uses-sdk", &versions, |_| {});
            for permission in &self.permissions {
                out.element("uses-permission", &[("name", Text(permission))], |_| {});
            }
            let application = [
                ("label", Text(&self.label)),
                ("hasCode", Bool(false)),
                ("debuggable", Bool(self.is_debuggable)),
                // The program is started from the folder that Android unpacks it to.
                ("extractNativeLibs", Bool(true)),
            ];
            out.element("application", &application, |out| self.activity(out));
        });
        out.namespace(0x0101);
        out.finish()
    }

    fn activity(&self, out: &mut Writer) {
        use Value::*;
        let activity = [
            ("theme", Reference(THEME)),
            ("label", Text(&self.label)),
            ("name", Text("android.app.NativeActivity")),
            ("exported", Bool(true)),
            ("configChanges", Flags(CONFIG_CHANGES)),
        ];
        out.element("activity", &activity, |out| {
            let library = [("name", Text("android.app.lib_name")), ("value", Text("main"))];
            out.element("meta-data", &library, |_| {});
            out.element("intent-filter", &[], |out| {
                out.element("action", &[("name", Text("android.intent.action.MAIN"))], |_| {});
                out.element("category", &[("name", Text("android.intent.category.LAUNCHER"))], |_| {});
            });
        });
    }
}

/// Whether Android takes this as an app's id: two or more words that begin with a letter.
pub fn is_app_id(id: &str) -> bool {
    let is_word = |word: &str| {
        word.starts_with(|c: char| c.is_ascii_alphabetic())
            && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    id.len() <= 200 && id.contains('.') && id.split('.').all(is_word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_ids() {
        assert!(is_app_id("org.example.my_app2"));
        for id in ["", "app", "org.", ".org", "org.2d", "org.a-b", "org.a b", "org.a;reboot"] {
            assert!(!is_app_id(id), "{id}");
        }
    }

    #[test]
    fn attributes_are_in_order() {
        assert!(ATTRIBUTES.windows(2).all(|it| it[0].1 < it[1].1));
    }
}
