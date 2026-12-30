pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Elea

// What a click on the photo does: cover a spot, in one of two ways, or correct a red eye.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    required property SpotTool tool
    required property EyeTool eyeTool
    // Whether a click corrects an eye, and whether it may.
    required property bool eyeing
    required property bool eyes
    required property string removeKey
    readonly property int chosen: root.eyeing ? root.eyeTool.chosen : root.tool.chosen
    readonly property int count: root.eyeing ? root.eyeTool.marks.length : root.tool.marks.length
    readonly property bool showsMarks: root.eyeing ? root.eyeTool.showsMarks : root.tool.showsMarks
    readonly property bool warns: root.eyeing ? root.eyeTool.notice !== EyeTool.Notice.Nothing
                                              : root.tool.notice !== SpotTool.Notice.Nothing

    // The user wants to be rid of the chosen one.
    signal removed()
    signal eyeingToggled()

    function covers(copies: bool) {
        if (root.eyeing)
            root.eyeingToggled()
        root.tool.copies = copies
    }

    function aboutSpots(): string {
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

    function aboutEyes(): string {
        if (root.eyeTool.needsFile)
            return qsTr("Looking at the photo in full size …")
        switch (root.eyeTool.notice) {
        case EyeTool.Notice.NoPupil:
            return qsTr("No red pupil found there. Click right on the pupil.")
        case EyeTool.Notice.Full:
            return qsTr("No further eye fits: a photo has at most %1.").arg(root.eyeTool.most)
        default:
            return qsTr("Click a red pupil.")
        }
    }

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
        text: root.eyeing ? root.aboutEyes() : root.aboutSpots()
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 13
        Accessible.role: root.warns ? Accessible.AlertMessage : Accessible.StaticText
        onTextChanged: if (root.visible && root.warns) about.Accessible.announce(about.text)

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
            text: qsTr("Heal")
            chosen: !root.eyeing && !root.tool.copies
            onClicked: root.covers(false)
        }
        Choice {
            objectName: "copies"
            text: qsTr("Copy")
            chosen: !root.eyeing && root.tool.copies
            onClicked: root.covers(true)
        }
        Choice {
            objectName: "eyes"
            visible: root.eyes
            text: qsTr("Eyes")
            chosen: root.eyeing
            onClicked: {
                if (root.eyeing)
                    return
                root.tool.leave()
                root.eyeingToggled()
            }
        }
    }
    ValueSlider {
        id: size
        objectName: "spotSize"
        Layout.fillWidth: true
        // A pupil tells its size itself.
        visible: !root.eyeing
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
    // The last one, as its buttons come and go.
    RowLayout {
        Layout.fillWidth: true
        spacing: 6

        Item { Layout.fillWidth: true }
        Tool {
            objectName: "removeSpot"
            visible: root.chosen >= 0
            iconName: "trash"
            tip: (root.eyeing ? qsTr("Undo the correction of this eye (%1)") : qsTr("Delete the spot (%1)")).arg(root.removeKey)
            onClicked: root.removed()
        }
        Tool {
            objectName: "showSpots"
            visible: root.count > 0
            fill: root.showsMarks ? Theme.controlPressed : "transparent"
            iconName: "eye"
            tip: qsTr("Show marks")
            Accessible.checkable: true
            Accessible.checked: root.showsMarks
            onClicked: {
                if (root.eyeing)
                    root.eyeTool.showsMarks = !root.eyeTool.showsMarks
                else
                    root.tool.showsMarks = !root.tool.showsMarks
            }
        }
    }
}
