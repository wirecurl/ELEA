pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// The persons of a photo while one of them is chosen for a mask, each as a small picture from it.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    required property MaskTool tool
    // As PersonStage has it.
    required property int pointed
    // Who of them the pointer or the keys are at here.
    property int at: -1
    readonly property bool full: root.tool.persons.some(person => !person.free)

    // They were asked for, and nothing else is being done when they come.
    function begin() {
        root.at = -1
        const first = root.tool.persons.findIndex(person => person.free)
        grid.reached = Math.max(0, first)
        tiles.itemAt(first)?.forceActiveFocus(root.tool.isByKeys() ? Qt.TabFocusReason : Qt.OtherFocusReason)
    }

    spacing: 12
    onVisibleChanged: if (root.visible) root.begin()

    RowLayout {
        Layout.fillWidth: true
        spacing: 4

        AppLabel {
            objectName: "personsHeading"
            Layout.fillWidth: true
            text: root.tool.choosesAround ? qsTr("Choose the person to leave out, here or on the photo.")
                                          : qsTr("Choose a person, here or on the photo.")
            wrapMode: Text.Wrap
            color: Theme.text
            font.pixelSize: 14
            font.weight: Font.Medium
        }
        IconButton {
            objectName: "stopChoosing"
            Layout.alignment: Qt.AlignTop
            implicitHeight: 36
            leftPadding: 8
            rightPadding: 8
            iconName: "close"
            tip: qsTr("Choose nobody")
            onClicked: root.tool.stopSearch()
        }
    }
    Grid {
        id: grid

        // The one the Tab key goes to; the arrow keys go on from there.
        property int reached: 0

        function go(from: int, by: int) {
            for (let index = from + by; index >= 0 && index < tiles.count; index += by) {
                const tile = tiles.itemAt(index)
                if (!tile.enabled)
                    continue
                tile.forceActiveFocus(Qt.TabFocusReason)
                return
            }
        }

        objectName: "persons"
        columns: 4
        spacing: 8
        Accessible.role: Accessible.Grouping
        Accessible.name: qsTr("%n person(s) in the photo", "", tiles.count)
        Accessible.description: limit.text

        Repeater {
            id: tiles
            model: root.tool.persons.length

            AbstractButton {
                id: tile

                required property int index
                readonly property var facts: root.tool.persons[tile.index]
                readonly property string side: tile.facts?.across < 1 / 3 ? qsTr("left")
                                             : tile.facts?.across > 2 / 3 ? qsTr("right") : qsTr("middle")
                readonly property bool pointed: tile.index === root.pointed

                // Leaves alone whom the pointer went on to already.
                function point(isAt: bool) {
                    if (isAt || root.at === tile.index)
                        root.at = isAt ? tile.index : -1
                }

                objectName: "person" + tile.index
                padding: 3
                enabled: tile.facts?.free ?? false
                opacity: tile.enabled ? 1 : 0.4
                focusPolicy: tile.index === grid.reached ? Qt.TabFocus : Qt.NoFocus
                Accessible.role: Accessible.Button
                Accessible.name: qsTr("Person %1, %2").arg(tile.facts?.letter ?? "").arg(tile.side)
                onActiveFocusChanged: if (tile.activeFocus) grid.reached = tile.index
                onVisualFocusChanged: tile.point(tile.visualFocus)
                onClicked: root.tool.choosePerson(tile.index)
                Keys.onReturnPressed: tile.click()
                Keys.onEnterPressed: tile.click()
                Keys.onLeftPressed: grid.go(tile.index, -1)
                Keys.onRightPressed: grid.go(tile.index, 1)
                Keys.onUpPressed: grid.go(tile.index, -grid.columns)
                Keys.onDownPressed: grid.go(tile.index, grid.columns)

                // Also over somebody who cannot be chosen, to see who that is.
                HoverHandler {
                    cursorShape: tile.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                    onHoveredChanged: tile.point(hovered)
                }

                background: Rectangle {
                    radius: 10
                    color: tile.pointed ? Theme.accent : "transparent"
                }
                contentItem: Item {
                    implicitWidth: 60
                    implicitHeight: implicitWidth / root.tool.cutAspect

                    Rectangle {
                        id: view

                        readonly property rect cut: tile.facts?.cut ?? Qt.rect(0, 0, 1, 1)
                        readonly property real scaling: Math.min(width / cut.width, height / cut.height)

                        anchors.fill: parent
                        color: Theme.viewerBackground
                        clip: true

                        Item {
                            x: view.width / 2 - (view.cut.x + view.cut.width / 2) * view.scaling
                            y: view.height / 2 - (view.cut.y + view.cut.height / 2) * view.scaling
                            scale: view.scaling
                            transformOrigin: Item.TopLeft

                            // Without its light and colour.
                            Image {
                                width: root.editor.photo.width
                                height: root.editor.photo.height
                                source: root.editor.original
                                asynchronous: true
                                mipmap: true
                                transform: Matrix4x4 { matrix: root.editor.placing }
                            }
                        }
                    }
                    PersonLetter {
                        anchors.left: parent.left
                        anchors.bottom: parent.bottom
                        anchors.margins: 3
                        letter: tile.facts?.letter ?? ""
                        pointed: tile.pointed
                    }
                }
            }
        }
    }
    AppLabel {
        id: limit
        objectName: "personsLimit"
        Layout.fillWidth: true
        text: root.full ? qsTr("The masks of this photo are of two selections already. Only a person who has a mask can be chosen.")
                        : qsTr("All masks of a photo together can be of two selections at most: subject, sky or persons.")
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 12
    }
}
