import QtQuick
import QtQuick.Controls.Basic
import Elea

// Text of a dialog as wide as what it stands in.
Label {
    width: parent ? parent.width : 0
    visible: text !== ""
    wrapMode: Text.Wrap
    color: Theme.secondaryText
    font.pixelSize: 14
}
