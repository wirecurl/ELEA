pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Chooses the people, places or whatever else one criterion of a smart album names.
AppDialog {
    id: root

    required property SmartAlbumForm form
    // As in SmartAlbumForm.chosen.
    property string list
    property string about
    // While nothing was looked for, and while there is nothing to look for.
    property string findText
    property string noneFoundText
    property string noneText
    property list<string> picked

    // As many as the server takes.
    readonly property int most: 10
    readonly property var offered: root.visible ? root.form.offered(root.list, search.text) : []

    function toggle(id: string) {
        root.picked = root.picked.includes(id) ? root.picked.filter(other => other !== id) : [...root.picked, id]
    }

    acceptText: qsTr("Choose")
    onAboutToShow: {
        search.clear()
        root.picked = root.form.chosen[root.list]
    }
    onOpened: search.forceActiveFocus()
    onAccepted: root.form.choose(root.list, root.picked)

    contentItem: Column {
        spacing: 14

        AppLabel {
            width: 420
            visible: text !== ""
            text: root.about
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 14
        }
        AppTextField {
            id: search
            objectName: "criteriaSearch"
            width: 420
            visible: root.offered.length > 0 || text !== ""
            placeholderText: root.findText
            Accessible.name: placeholderText
        }
        ListView {
            id: choices
            objectName: "criteriaChoices"
            width: 420
            height: Math.min(contentHeight, 320)
            visible: count > 0
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: root.offered
            ScrollBar.vertical: ScrollBar {}

            delegate: CheckDelegate {
                id: choice
                required property var modelData
                width: choices.width
                text: choice.modelData.label
                enabled: checked || root.picked.length < root.most
                checked: root.picked.includes(choice.modelData.value)
                Accessible.name: text
                Accessible.description: choice.modelData.detail
                nextCheckState: () => {
                    root.toggle(choice.modelData.value)
                    return choice.checkState
                }

                indicator: Rectangle {
                    x: choice.width - width - choice.rightPadding
                    y: (choice.height - height) / 2
                    width: 22
                    height: 22
                    radius: 6
                    color: choice.checked ? Theme.accent : "transparent"
                    border.width: choice.checked ? 0 : 1.5
                    border.color: Theme.trackHover
                    opacity: choice.enabled ? 1 : 0.4

                    Image {
                        anchors.centerIn: parent
                        visible: choice.checked
                        sourceSize: Qt.size(15, 15)
                        source: Theme.icon("check")
                    }
                }
                contentItem: Row {
                    spacing: 12

                    Face {
                        id: face
                        visible: root.list === "people" || root.list === "withoutPeople"
                        width: 40
                        height: 40
                        face: choice.modelData.face
                    }
                    Column {
                        anchors.verticalCenter: parent.verticalCenter
                        width: choice.availableWidth - choice.indicator.width - parent.spacing
                               - (face.visible ? face.width + parent.spacing : 0)

                        AppLabel {
                            width: parent.width
                            text: choice.text
                            elide: Text.ElideRight
                            color: choice.enabled ? Theme.text : Theme.tertiaryText
                            font.pixelSize: 14
                            font.weight: Font.Medium
                        }
                        AppLabel {
                            width: parent.width
                            visible: text !== ""
                            text: choice.modelData.detail
                            elide: Text.ElideRight
                            color: Theme.secondaryText
                            font.pixelSize: 13
                        }
                    }
                }
                background: Rectangle {
                    radius: 10
                    color: choice.hovered || choice.visualFocus ? Theme.controlHover : "transparent"
                }
            }
        }
        AppLabel {
            width: 420
            visible: text !== ""
            text: root.offered.length === 0 ? (search.text !== "" ? root.noneFoundText : root.noneText)
                  : root.picked.length >= root.most ? qsTr("No more than %1 can be chosen.").arg(Qt.locale().toString(root.most)) : ""
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 14
        }
    }
}
