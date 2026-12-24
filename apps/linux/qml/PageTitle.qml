import QtQuick
import QtQuick.Controls.Basic
import Elea

// The title of a page on one line, with a detail beside it in grey. Where there is less room than both take, the title is
// cut first, as the detail says what changes.
Row {
    id: root

    required property string title
    property string detail
    property color detailColor: Theme.secondaryText
    property real room: Number.POSITIVE_INFINITY
    readonly property real detailSpace: root.detail !== "" ? detailLabel.implicitWidth + spacing : 0
    // The width it takes with enough room.
    readonly property real unfolded: titleLabel.implicitWidth + detailSpace

    spacing: 12

    Label {
        id: titleLabel
        // Of a short title some letters would not say much.
        width: Math.max(0, Math.min(implicitWidth, Math.max(root.room - root.detailSpace, Math.min(root.room, 120))))
        elide: Text.ElideRight
        text: root.title
        color: Theme.text
        font.pixelSize: 22
        font.weight: Font.ExtraBold
        font.letterSpacing: -0.5
    }

    Label {
        id: detailLabel
        anchors.baseline: titleLabel.baseline
        width: Math.max(0, Math.min(implicitWidth, root.room - titleLabel.width - root.spacing))
        // Rather nothing than its first letters alone.
        visible: text !== "" && width >= Math.min(implicitWidth, 60)
        elide: Text.ElideRight
        text: root.detail
        color: root.detailColor
        font.pixelSize: 22
        font.weight: Font.Bold
        font.letterSpacing: -0.5
    }
}
