pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// What the criteria of a smart album match now: how much, and the newest of it.
Column {
    id: root

    required property SmartAlbumForm form
    readonly property bool failed: root.form.preview === SmartAlbumForm.Preview.Failed

    spacing: 12

    Label {
        text: qsTr("What it shows now")
        color: Theme.secondaryText
        font.pixelSize: 13
        font.weight: Font.DemiBold
    }
    Label {
        width: parent.width
        visible: text !== ""
        text: {
            if (root.failed)
                return Library.describeLive(root.form.previewProblem)
            // A wrong time says so itself.
            if (root.form.preview === SmartAlbumForm.Preview.Incomplete)
                return root.form.timeProblem === SmartAlbumForm.TimeProblem.None ? qsTr("Choose at least one criterion.") : ""
            return root.form.matches > 0 ? qsTr("%Ln item(s)", "", root.form.matches)
                   : root.form.matches === 0 ? qsTr("Nothing in your library meets all criteria yet.") : ""
        }
        wrapMode: Text.Wrap
        color: root.failed ? Theme.danger : root.form.matches >= 0 ? Theme.text : Theme.secondaryText
        font.pixelSize: root.form.matches > 0 ? 18 : 14
        font.weight: root.form.matches > 0 ? Font.Bold : Font.Normal
        onTextChanged: if (text !== "") Accessible.announce(text)
    }
    IconButton {
        visible: root.failed
        text: qsTr("Try Again")
        fill: Theme.control
        onClicked: root.form.askPreview()
    }
    AppBusyIndicator {
        anchors.horizontalCenter: parent.horizontalCenter
        // What was there before stays until the answer comes.
        running: root.form.preview === SmartAlbumForm.Preview.Asking && root.form.matches < 0
        visible: running
    }
    Grid {
        id: grid
        readonly property real side: (root.width - 2 * columnSpacing) / columns
        columns: 3
        spacing: 4
        visible: root.form.newest.length > 0
        opacity: root.form.preview === SmartAlbumForm.Preview.Asking ? 0.6 : 1
        Behavior on opacity { NumberAnimation { duration: Theme.fast } }

        Repeater {
            model: root.form.newest

            RoundedImage {
                required property var modelData
                width: grid.side
                height: grid.side
                radius: 6
                source: Library.imageSource(modelData, "small")
                sourceSize: Qt.size(width * 2, height * 2)
            }
        }
    }
}
