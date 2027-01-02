pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import QtQuick.Layouts
import Elea

// Chooses whom the improvements are for: all persons of the photo or one of them, each as a small picture from it.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    required property Improvements improvements
    readonly property int chosen: root.improvements.people.findIndex(person => person.chosen)

    spacing: 8
    onChosenChanged: grid.reached = Math.max(0, root.chosen)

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

        objectName: "people"
        columns: 6
        spacing: 2
        Accessible.role: Accessible.Grouping
        Accessible.name: qsTr("For whom?")
        Accessible.description: limit.text

        Repeater {
            id: tiles
            model: root.improvements.people.length
            onCountChanged: grid.reached = Math.max(0, root.chosen)

            AbstractButton {
                id: tile

                required property int index
                readonly property var facts: root.improvements.people[tile.index]
                readonly property bool everyone: tile.facts?.everyone ?? false

                objectName: "improvePerson" + tile.index
                implicitWidth: 48
                implicitHeight: 48
                padding: 3
                enabled: tile.facts?.free ?? false
                opacity: tile.enabled ? 1 : 0.4
                focusPolicy: tile.index === grid.reached ? Qt.TabFocus : Qt.NoFocus
                hoverEnabled: true
                Accessible.role: Accessible.RadioButton
                Accessible.name: !tile.facts ? "" : tile.everyone ? qsTr("All")
                                                                  : MaskWords.person(tile.facts.letter, tile.facts.across)
                Accessible.checkable: true
                Accessible.checked: tile.facts?.chosen ?? false
                onActiveFocusChanged: if (tile.activeFocus) grid.reached = tile.index
                onClicked: root.improvements.choosePerson(tile.index)
                Keys.onReturnPressed: tile.click()
                Keys.onEnterPressed: tile.click()
                Keys.onLeftPressed: grid.go(tile.index, -1)
                Keys.onRightPressed: grid.go(tile.index, 1)
                Keys.onUpPressed: grid.go(tile.index, -grid.columns)
                Keys.onDownPressed: grid.go(tile.index, grid.columns)

                background: Rectangle {
                    radius: 10
                    color: "transparent"
                    border.width: 2
                    border.color: tile.visualFocus ? Theme.text : tile.facts?.chosen ? Theme.accent
                                  : tile.hovered ? Theme.controlHover : "transparent"
                }
                contentItem: Loader {
                    sourceComponent: tile.everyone ? all : one
                }

                Component {
                    id: all

                    Rectangle {
                        radius: 7
                        color: Theme.control

                        Column {
                            anchors.centerIn: parent
                            spacing: 1

                            IconImage {
                                anchors.horizontalCenter: parent.horizontalCenter
                                source: Theme.icon("people")
                                sourceSize: Qt.size(16, 16)
                                color: Theme.text
                            }
                            AppLabel {
                                anchors.horizontalCenter: parent.horizontalCenter
                                text: qsTr("All")
                                color: Theme.text
                                font.pixelSize: 11
                                font.weight: Font.Medium
                            }
                        }
                    }
                }
                Component {
                    id: one

                    PersonPicture {
                        editor: root.editor
                        cut: tile.facts?.cut ?? Qt.rect(0, 0, 1, 1)
                        letter: tile.facts?.letter ?? ""
                        letterSize: 16
                    }
                }
            }
        }
    }
    AppLabel {
        id: limit
        objectName: "peopleLimit"
        Layout.fillWidth: true
        visible: text !== ""
        text: root.improvements.people.some(person => !person.free) ? MaskWords.personsTaken : ""
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 12
    }
}
