pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// The correction, the built-in looks and the user's presets, each as a picture of the very photo in it, and how much
// there is of the one it has.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    // Whether it is in view.
    property bool active: false
    property int columns: 3
    // Whether the photo only stands for others, each of which is fitted on its own.
    property bool forMany: false
    readonly property alias styled: looks.styled

    // Something to tell the user in passing.
    signal said(string text)
    // Something came up that should be seen.
    signal opened(Item item)

    spacing: 12

    EditLooks {
        id: looks
        objectName: "looks"
        editor: root.editor
        forMany: root.forMany
        active: root.active
        onSaved: name => {
            saveDialog.close()
            root.said(qsTr("Preset “%1” saved.").arg(name))
        }
        onNotSaved: problem => saveDialog.problem = Library.describeLive(problem)
        onRowChanged: {
            if (!tiles.itemAt(grid.reached)?.activeFocus)
                grid.reached = Math.max(0, looks.row)
            // The controls of a look at the bottom would be out of sight.
            if (looks.styled)
                Qt.callLater(() => root.opened(laid))
        }
    }

    component Note: AppLabel {
        Layout.fillWidth: true
        visible: text !== ""
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 12
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 4

        AppComboBox {
            id: collection
            objectName: "collection"
            Layout.fillWidth: true
            visible: looks.collections.length > 1
            textRole: "label"
            valueRole: "value"
            model: looks.collections
            currentIndex: looks.collections.findIndex(choice => choice.value === looks.collection)
            Accessible.name: qsTr("Collection")
            onActivated: index => {
                looks.collection = looks.collections[index].value
                // Choosing replaced the binding.
                currentIndex = Qt.binding(() => looks.collections.findIndex(choice => choice.value === looks.collection))
            }
        }
        AppLabel {
            Layout.fillWidth: true
            visible: !collection.visible
            text: looks.collections[0]?.label ?? ""
            elide: Text.ElideRight
            color: Theme.text
            font.pixelSize: 14
            font.weight: Font.Medium
        }
        IconButton {
            objectName: "fit"
            enabled: looks.canChangeExact
            iconName: "wand"
            color: looks.exact ? Theme.text : Theme.accent
            tip: root.forMany ? qsTr("Fit to each photo") : qsTr("Fit to this photo")
            Accessible.checkable: true
            Accessible.checked: !looks.exact
            onClicked: {
                looks.setExact(!looks.exact)
                if (root.forMany)
                    root.said(looks.exact ? qsTr("Not fitted to the photos") : qsTr("Fitted to each photo"))
                else
                    root.said(looks.exact ? qsTr("Not fitted to this photo") : qsTr("Fitted to this photo"))
            }
        }
        IconButton {
            objectName: "savePreset"
            visible: !root.forMany
            enabled: looks.savable
            iconName: "bookmark-plus"
            tip: qsTr("Save as preset…")
            onClicked: {
                if (root.editor.colourKnown)
                    saveDialog.open()
                else
                    root.said(qsTr("Not saved: a newer version of %1 edited this photo, and the preset would lack what this one does not know.").arg(Application.displayName))
            }
        }
    }
    Note {
        objectName: "problem"
        Accessible.role: Accessible.AlertMessage
        text: {
            if (root.forMany && looks.problem !== EditLooks.Problem.None)
                return qsTr("The preview is not fitted, because this photo cannot be fitted right now. Every photo is fitted when you apply it.")
            switch (looks.problem) {
            case EditLooks.Problem.Offline:
                return qsTr("No connection to the server. Until it is back, looks are not fitted to this photo.")
            case EditLooks.Problem.NotReady:
                return qsTr("This photo is still being prepared. Until then, looks are not fitted to it.")
            case EditLooks.Problem.Failed:
                return qsTr("Looks cannot be fitted to this photo right now.")
            }
            return ""
        }
    }
    GridLayout {
        id: grid

        // The tile the Tab key goes to; the arrow keys go on from there.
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

        Layout.fillWidth: true
        columns: root.columns
        columnSpacing: 12
        rowSpacing: 12
        uniformCellWidths: true
        Accessible.role: Accessible.Grouping
        Accessible.name: qsTr("Looks")

        Repeater {
            id: tiles
            model: looks

            AbstractButton {
                id: tile

                required property int index
                required property string name
                required property var picture
                required property bool chosen
                required property bool awaited
                required property bool usable

                objectName: "look" + index
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
                // Below each row of tiles is one for the controls of a look in it.
                Layout.row: 2 * Math.floor(index / root.columns) + 1
                Layout.column: index % root.columns
                enabled: usable
                hoverEnabled: true
                focusPolicy: index === grid.reached ? Qt.TabFocus : Qt.NoFocus
                Accessible.role: Accessible.RadioButton
                Accessible.name: awaited ? qsTr("%1, is being fitted to this photo").arg(name) : name
                Accessible.checkable: true
                Accessible.checked: chosen
                ToolTip.text: name
                ToolTip.visible: hovered && label.truncated
                ToolTip.delay: 700
                onActiveFocusChanged: if (activeFocus) grid.reached = index
                onClicked: {
                    tile.forceActiveFocus(Qt.MouseFocusReason)
                    looks.choose(index)
                }
                Keys.onReturnPressed: tile.click()
                Keys.onEnterPressed: tile.click()
                Keys.onLeftPressed: grid.go(tile.index, -1)
                Keys.onRightPressed: grid.go(tile.index, 1)
                Keys.onUpPressed: grid.go(tile.index, -root.columns)
                Keys.onDownPressed: grid.go(tile.index, root.columns)

                contentItem: ColumnLayout {
                    spacing: 6

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: width
                        radius: 10
                        color: Theme.control
                        opacity: tile.enabled ? 1 : 0.4

                        StylePicture {
                            anchors.fill: parent
                            radius: parent.radius
                            image: tile.picture
                        }
                        Rectangle {
                            anchors.fill: parent
                            radius: parent.radius
                            color: Theme.viewerBackground
                            opacity: tile.awaited ? 0.5 : 0
                        }
                        AppBusyIndicator {
                            anchors.centerIn: parent
                            running: tile.awaited
                        }
                        Rectangle {
                            anchors.fill: parent
                            anchors.margins: -3
                            radius: parent.radius + 3
                            color: "transparent"
                            border.width: 2
                            border.color: tile.visualFocus ? Theme.text : tile.chosen ? Theme.accent
                                          : tile.hovered ? Theme.controlHover : "transparent"
                        }
                    }
                    AppLabel {
                        id: label
                        Layout.fillWidth: true
                        text: tile.name
                        elide: Text.ElideRight
                        horizontalAlignment: Text.AlignHCenter
                        color: tile.chosen ? Theme.text : Theme.secondaryText
                        font.pixelSize: 12
                        font.weight: tile.chosen ? Font.DemiBold : Font.Normal
                    }
                }
            }
        }
        Pane {
            id: laid
            objectName: "chosenLook"
            Layout.fillWidth: true
            // Above all of them when it is one of another collection.
            Layout.row: looks.row < 0 ? 0 : 2 * Math.floor(looks.row / root.columns) + 2
            Layout.column: 0
            Layout.columnSpan: root.columns
            visible: looks.styled
            padding: 12
            Accessible.role: Accessible.Grouping
            Accessible.name: looks.styleName
            background: Rectangle {
                radius: 12
                color: Theme.control
            }

            contentItem: ColumnLayout {
                spacing: 8

                AppLabel {
                    Layout.fillWidth: true
                    text: looks.styleName
                    elide: Text.ElideRight
                    color: Theme.text
                    font.pixelSize: 14
                    font.weight: Font.Medium
                }
                AmountSlider {
                    objectName: "strength"
                    Layout.fillWidth: true
                    enabled: looks.canChangeStrength
                    editor: root.editor
                    setting: EditAmount.Setting.Strength
                    label: qsTr("Strength")
                    labelWidth: 60
                }
                Repeater {
                    model: looks.notes

                    Note {
                        required property string modelData
                        text: modelData
                    }
                }
            }
        }
    }
    Note {
        text: looks.laterPresets > 0 ? qsTr("%Ln preset(s) need a newer version of %1.", "", looks.laterPresets).arg(Application.displayName)
              : !looks.hasPresets ? qsTr("You can import presets of Lightroom and LUTs in the web app.") : ""
    }

    SavePresetDialog {
        id: saveDialog
        objectName: "savePresetDialog"
        groups: looks.groups
        hasMoreThanExposure: looks.hasMoreThanExposure
        busy: looks.saving
        onChosen: (name, group, whole) => looks.save(name, group, whole)
    }
}
