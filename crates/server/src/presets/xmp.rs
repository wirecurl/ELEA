//! Lightroom presets as XMP, and the XMP of a DNG file.

use elea_protocol::PresetFailureReason;
use roxmltree::{Document, Node, ParsingOptions};

use super::camera_raw::{Profile, Settings};
use super::{Origin, title};

const CAMERA_RAW: &str = "http://ns.adobe.com/camera-raw-settings/1.0/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
/// The most elements and attributes of a file, far above what a preset with many masks has.
const MAX_NODES: u32 = 200_000;

/// The settings in an XMP packet, and what it calls itself.
pub fn read(text: &str, language: Option<&str>) -> Result<(Settings, Origin), PresetFailureReason> {
    let options = ParsingOptions { allow_dtd: false, nodes_limit: MAX_NODES, ..ParsingOptions::default() };
    let document = Document::parse_with_options(text, options).map_err(|_| PresetFailureReason::Damaged)?;
    let mut settings = Settings::default();
    let mut origin = Origin::default();
    let mut found = false;
    // Only the first: with one in another, each setting would be read once for every level around it.
    let packet = document.descendants().find(|node| node.has_tag_name((RDF, "RDF")));
    for description in packet.iter().flat_map(Node::children).filter(is_description) {
        for attribute in description.attributes().filter(|attribute| attribute.namespace() == Some(CAMERA_RAW)) {
            found = true;
            settings.values.insert(attribute.name().to_owned(), attribute.value().to_owned());
        }
        for element in camera_raw(&description) {
            found = true;
            property(element, language, &mut settings, &mut origin);
        }
    }
    if found { Ok((settings, origin)) } else { Err(PresetFailureReason::NotAPreset) }
}

fn property(element: Node<'_, '_>, language: Option<&str>, settings: &mut Settings, origin: &mut Origin) {
    let name = element.tag_name().name();
    let Some(content) = element.children().find(Node::is_element) else {
        let attributes = element.attributes().any(|attribute| attribute.namespace() == Some(CAMERA_RAW));
        if attributes {
            structure(name, element, settings);
        } else {
            settings.values.insert(name.to_owned(), element.text().unwrap_or_default().to_owned());
        }
        return;
    };
    let items = || content.children().filter(|item| item.has_tag_name((RDF, "li")));
    if content.has_tag_name((RDF, "Alt")) {
        let text = translated(items(), language);
        match name {
            "Name" => origin.name = text,
            "Group" => origin.group = text,
            _ => {}
        }
    } else if content.has_tag_name((RDF, "Seq")) || content.has_tag_name((RDF, "Bag")) {
        if items().any(|item| item.children().any(|child| child.is_element()) || item.attributes().len() > 0) {
            settings.structures.insert(name.to_owned());
        } else if items().next().is_some() {
            let texts = items().map(|item| item.text().unwrap_or_default().to_owned());
            settings.lists.insert(name.to_owned(), texts.collect());
        }
    } else {
        structure(name, if is_description(&content) { content } else { element }, settings);
    }
}

/// A setting with settings of its own: the profile, or something that is only known to be there.
fn structure(name: &str, content: Node<'_, '_>, settings: &mut Settings) {
    let value = |name: &str| {
        content.attribute((CAMERA_RAW, name)).or_else(|| {
            camera_raw(&content).find(|element| element.tag_name().name() == name).and_then(|element| element.text())
        })
    };
    if name == "Look" {
        // Its own settings are in `Parameters`, as attributes or as elements.
        let within = || {
            let nodes = content.descendants();
            nodes.flat_map(|node| {
                let element = (node.tag_name().namespace() == Some(CAMERA_RAW))
                    .then(|| (node.tag_name().name(), node.text().unwrap_or_default()));
                let attributes = node.attributes().filter(|attribute| attribute.namespace() == Some(CAMERA_RAW));
                attributes.map(|attribute| (attribute.name(), attribute.value())).chain(element)
            })
        };
        settings.profile = Some(Profile {
            name: value("Name").and_then(title),
            grey: within().any(|(name, value)| name == "ConvertToGrayscale" && value.eq_ignore_ascii_case("true")),
            table: within().any(|(name, _)| matches!(name, "RGBTable" | "LookTable") || name.starts_with("Table_")),
        });
    } else if value("Active").is_none_or(|active| active.eq_ignore_ascii_case("true")) {
        settings.structures.insert(name.to_owned());
    }
}

/// The text in the language asked for, else the default, else the first.
fn translated<'a>(items: impl Iterator<Item = Node<'a, 'a>>, language: Option<&str>) -> Option<String> {
    let texts: Vec<(&str, String)> = items
        .filter_map(|item| Some((item.attribute((XML, "lang")).unwrap_or_default(), title(item.text()?)?)))
        .collect();
    let primary = |tag: &str| tag.split(['-', '_']).next().unwrap_or(tag).to_ascii_lowercase();
    let wanted = language.map(primary);
    let same = |lang: &str| wanted.as_ref().is_some_and(|wanted| primary(lang) == *wanted);
    let best =
        texts.iter().find(|(lang, _)| same(lang)).or_else(|| texts.iter().find(|(lang, _)| *lang == "x-default"));
    best.or(texts.first()).map(|(_, text)| text.clone())
}

fn is_description(node: &Node<'_, '_>) -> bool {
    node.has_tag_name((RDF, "Description"))
}

fn camera_raw<'a, 'input>(node: &Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children().filter(|child| child.is_element() && child.tag_name().namespace() == Some(CAMERA_RAW))
}
