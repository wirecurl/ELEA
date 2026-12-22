import QtQuick
import QtQuick.Effects
import Elea

// The frosted glass behind a page header: what scrolls beneath it shows through, blurred.
// `content` must start where the glass's parent starts.
Item {
    id: root

    required property Item content
    property color ground: Theme.plainGround

    // The blur also takes in what lies just below, so the bottom edge does not smear.
    Item {
        id: area
        width: root.width
        height: root.height + 48
        visible: false
    }

    // The content over the page's ground, which it may leave transparent.
    Item {
        id: backing
        width: area.width
        height: area.height
        visible: false

        Rectangle {
            anchors.fill: parent
            color: root.ground
        }

        ShaderEffectSource {
            anchors.fill: parent
            sourceItem: root.content
            sourceRect: Qt.rect(root.x, root.y, area.width, area.height)
            textureSize: Qt.size(Math.ceil(area.width / 2), Math.ceil(area.height / 2))
        }
    }

    MultiEffect {
        id: blur
        anchors.fill: area
        visible: false
        source: backing
        autoPaddingEnabled: false
        blurEnabled: true
        blur: 1.0
        blurMax: 48
    }

    ShaderEffectSource {
        id: blurred
        visible: false
        sourceItem: blur
        textureSize: Qt.size(Math.ceil(area.width / 2), Math.ceil(area.height / 2))
    }

    Frost {
        anchors.fill: parent
        source: blurred
        backdrop: area
        radius: 0
        border: 0
        shadow: false
        tint: Qt.rgba(root.ground.r, root.ground.g, root.ground.b, 0.74)
    }
}
