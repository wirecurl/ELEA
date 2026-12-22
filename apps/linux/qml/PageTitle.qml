import QtQuick
import QtQuick.Controls.Basic
import Elea

// The title of a page on one line, with a detail beside it in grey.
Row {
    id: root

    required property string title
    property string detail
    property color detailColor: Theme.secondaryText

    spacing: 12

    Label {
        id: titleLabel
        text: root.title
        color: Theme.text
        font.pixelSize: 22
        font.weight: Font.ExtraBold
        font.letterSpacing: -0.5
    }

    Label {
        anchors.baseline: titleLabel.baseline
        visible: text !== ""
        text: root.detail
        color: root.detailColor
        font.pixelSize: 22
        font.weight: Font.Bold
        font.letterSpacing: -0.5
    }
}
