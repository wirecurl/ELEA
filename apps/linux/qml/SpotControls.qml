pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Elea

// How the chosen spot covers what is under it, and the next ones.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    required property SpotTool tool
    required property string removeKey

    // The user wants to be rid of the chosen one.
    signal removed()

    spacing: 6

    component Tool: IconButton {
        implicitHeight: 36
        leftPadding: 8
        rightPadding: 8
    }

    // As high for every text, so that nothing moves.
    AppLabel {
        id: about
        objectName: "spotAbout"
        Layout.fillWidth: true
        Layout.minimumHeight: 3 * lines.height
        text: {
            switch (root.tool.notice) {
            case SpotTool.Notice.Poor:
                return qsTr("May not quite fit. Drag the source somewhere else.")
            case SpotTool.Notice.NoPatch:
                return qsTr("Nothing in the photo fits there.")
            case SpotTool.Notice.Full:
                return qsTr("No further spot fits: a photo has at most 100, and long ones take more room.")
            default:
                return qsTr("Click a blemish or draw along a cable.")
            }
        }
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 13
        Accessible.role: root.tool.notice === SpotTool.Notice.Nothing ? Accessible.StaticText : Accessible.AlertMessage
        onTextChanged: if (root.visible && root.tool.notice !== SpotTool.Notice.Nothing) about.Accessible.announce(about.text)

        FontMetrics {
            id: lines
            font: about.font
        }
    }
    RowLayout {
        Layout.fillWidth: true
        spacing: 6

        Choice {
            objectName: "heals"
            iconName: "bandage"
            text: qsTr("Heal")
            chosen: !root.tool.copies
            onClicked: root.tool.copies = false
        }
        Choice {
            objectName: "copies"
            iconName: "stamp"
            text: qsTr("Copy")
            chosen: root.tool.copies
            onClicked: root.tool.copies = true
        }
        Item { Layout.fillWidth: true }
        Tool {
            objectName: "removeSpot"
            visible: root.tool.chosen >= 0
            iconName: "trash"
            tip: qsTr("Delete the spot (%1)").arg(root.removeKey)
            onClicked: root.removed()
        }
        Tool {
            objectName: "showSpots"
            visible: root.tool.marks.length > 0
            fill: root.tool.showsMarks ? Theme.controlPressed : "transparent"
            iconName: "eye"
            tip: qsTr("Show marks")
            Accessible.checkable: true
            Accessible.checked: root.tool.showsMarks
            onClicked: root.tool.showsMarks = !root.tool.showsMarks
        }
    }
    ValueSlider {
        id: size
        objectName: "spotSize"
        Layout.fillWidth: true
        label: qsTr("Size")
        value: root.tool.size
        least: 1
        greatest: 100
        neutral: 45
        onMoved: value => root.tool.resize(value)
        onSettled: root.tool.settleSize()

        Connections {
            target: root.editor
            function onLeapt() { size.letGo() }
        }
    }
}
