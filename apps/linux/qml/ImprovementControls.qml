pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// What can be made of a part of the photo, each as a picture of that, and how strong the one it has is.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    required property Improvements improvements
    required property MaskTool tool
    readonly property int columns: 4
    readonly property bool has: root.improvements.row >= 0
    readonly property bool ofSky: root.improvements.part === Improvements.Part.Sky
    readonly property bool ofSubject: !root.ofSky && root.improvements.nobody
    readonly property string problem: {
        // Not by the properties above, which may still be about the part before and would be read out so.
        const ofSky = root.improvements.part === Improvements.Part.Sky
        const ofSubject = root.improvements.nobody
        switch (root.improvements.state) {
        case Improvements.State.Searching:
            return (ofSky ? MaskWords.skySearched : ofSubject ? MaskWords.subjectSearched : MaskWords.personsSearched)
                    + " " + qsTr("This may take some seconds.")
        case Improvements.State.None:
            return ofSky ? MaskWords.noSky : ofSubject ? MaskWords.noSubject : MaskWords.noPersons
        case Improvements.State.Failed:
            return ofSky ? MaskWords.sky(root.improvements.problem)
                 : ofSubject ? Library.describeLive(root.improvements.problem) : MaskWords.persons(root.improvements.problem)
        default:
            return ""
        }
    }

    // The user wants to go on with this mask.
    signal adjusted(mask: int)
    // Something came up that should be seen.
    signal opened(item: Item)
    // What a screen reader is to say.
    signal told(text: string)

    function nameOf(kind: int): string {
        switch (kind) {
        case Improvements.Kind.Bluer:
            return qsTr("Bluer")
        case Improvements.Kind.Dramatic:
            return qsTr("Dramatic")
        case Improvements.Kind.Evening:
            return qsTr("Evening light")
        case Improvements.Kind.Brighter:
            return qsTr("Brighter")
        case Improvements.Kind.StandOut:
            return qsTr("Stand out")
        case Improvements.Kind.GreyAround:
            return qsTr("Rest in grey")
        default:
            return qsTr("None", "improvement")
        }
    }

    function reasonOf(unsuited: int): string {
        switch (unsuited) {
        case Improvements.Unsuited.White:
            return qsTr("This sky is almost only white. There is nothing in it to bring out.")
        case Improvements.Unsuited.Dark:
            return qsTr("There is nothing here that suits a dark night sky.")
        case Improvements.Unsuited.Glowing:
            return qsTr("This sky glows already and would not get any nicer.")
        case Improvements.Unsuited.NoBlue:
            return qsTr("“Bluer” is missing because there is hardly any blue in this sky.")
        case Improvements.Unsuited.NoClouds:
            return qsTr("“Dramatic” is missing because there are hardly any clouds.")
        case Improvements.Unsuited.OnlyBlue:
            return qsTr("“Evening light” is missing because this sky is all blue.")
        case Improvements.Unsuited.Greenish:
            return qsTr("“Evening light” is missing because it would turn this sky greenish.")
        case Improvements.Unsuited.Alone:
            return qsTr("“Stand out” and “Rest in grey” are missing because there is hardly anything of the photo around.")
        case Improvements.Unsuited.Colourless:
            return qsTr("“Rest in grey” is missing because the rest has hardly any colour already.")
        default:
            return ""
        }
    }

    spacing: 12
    onProblemChanged: if (root.visible && root.problem !== "") root.told(root.problem)

    Connections {
        target: root.improvements
        function onTakenAway(kind) { root.told(qsTr("“%1” was taken away.").arg(root.nameOf(kind))) }
        // What does not suit the photo is gone from the tiles as soon as it is gone from that, and the focus with it.
        function onModelAboutToBeReset() { grid.held = tiles.itemAt(grid.reached)?.activeFocus ?? false }
        function onModelReset() {
            grid.reached = Math.max(0, root.improvements.row)
            if (grid.held)
                Qt.callLater(() => tiles.itemAt(grid.reached)?.forceActiveFocus(Qt.TabFocusReason))
        }
    }
    onHasChanged: {
        if (!tiles.itemAt(grid.reached)?.activeFocus)
            grid.reached = Math.max(0, root.improvements.row)
        if (root.has)
            Qt.callLater(() => root.opened(laid))
    }

    component Note: AppLabel {
        Layout.fillWidth: true
        visible: text !== ""
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 12
    }

    ImprovementPeople {
        objectName: "improvementPeople"
        Layout.fillWidth: true
        visible: root.improvements.people.length > 0
        editor: root.editor
        improvements: root.improvements
    }
    GridLayout {
        id: grid

        // The tile the Tab key goes to; the arrow keys go on from there.
        property int reached: 0
        // Whether one of them had the focus before they changed.
        property bool held: false

        function go(from: int, by: int) {
            for (let index = from + by; index >= 0 && index < tiles.count; index += by) {
                const tile = tiles.itemAt(index)
                if (!tile.enabled)
                    continue
                tile.forceActiveFocus(Qt.TabFocusReason)
                return
            }
        }

        Layout.fillWidth: true
        visible: tiles.count > 0
        columns: root.columns
        columnSpacing: 8
        uniformCellWidths: true
        Accessible.role: Accessible.Grouping
        Accessible.name: root.ofSky ? qsTr("Sky") : root.ofSubject ? qsTr("Subject") : qsTr("People")

        Repeater {
            id: tiles
            model: root.improvements

            StyleTile {
                id: tile

                required property int index
                required property int kind
                required property bool usable

                objectName: "improvement" + index
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
                enabled: usable
                name: root.nameOf(kind)
                wraps: true
                focusPolicy: index === grid.reached ? Qt.TabFocus : Qt.NoFocus
                onActiveFocusChanged: if (activeFocus) grid.reached = index
                onClicked: {
                    tile.forceActiveFocus(Qt.MouseFocusReason)
                    root.improvements.choose(index)
                }
                Keys.onLeftPressed: grid.go(tile.index, -1)
                Keys.onRightPressed: grid.go(tile.index, 1)
            }
        }
        // As wide with fewer of them.
        Repeater {
            model: Math.max(0, root.columns - tiles.count)

            Item { Layout.fillWidth: true }
        }
    }
    Pane {
        id: laid
        objectName: "chosenImprovement"
        Layout.fillWidth: true
        visible: root.has
        padding: 12
        Accessible.role: Accessible.Grouping
        Accessible.name: root.nameOf(root.improvements.kind)
        background: Rectangle {
            radius: 12
            color: Theme.control
        }

        contentItem: ColumnLayout {
            spacing: 4

            RowLayout {
                spacing: 4

                AppLabel {
                    Layout.fillWidth: true
                    text: root.nameOf(root.improvements.kind)
                    elide: Text.ElideRight
                    color: Theme.text
                    font.pixelSize: 14
                    font.weight: Font.Medium
                }
                IconButton {
                    objectName: "adjustImprovement"
                    implicitHeight: 36
                    leftPadding: 8
                    rightPadding: 8
                    iconName: "sliders"
                    tip: qsTr("Adjust: go on with it as masks")
                    onClicked: root.adjusted(root.improvements.mask)
                }
            }
            ValueSlider {
                objectName: "improvementStrength"
                Layout.fillWidth: true
                label: qsTr("Strength")
                labelWidth: 60
                value: root.improvements.strength
                // At 0 nothing would tell any more which one it is.
                least: 1
                greatest: 100
                neutral: root.improvements.start
                onMoved: value => root.improvements.setStrength(value)
                onSettled: root.editor.settle()
            }
        }
    }
    Note {
        objectName: "improvementProblem"
        text: root.problem
        Accessible.role: Accessible.AlertMessage
    }
    IconButton {
        objectName: "retryImprovement"
        visible: root.improvements.state === Improvements.State.Failed
        text: qsTr("Try Again")
        fill: Theme.control
        onClicked: root.improvements.choosePart(root.improvements.part)
    }
    Note {
        objectName: "improvementFull"
        text: MaskWords.full(root.tool, root.improvements.full)
    }
    Note {
        objectName: "unsuited"
        text: root.improvements.unsuited.map(reason => root.reasonOf(reason)).join(" ")
    }
}
