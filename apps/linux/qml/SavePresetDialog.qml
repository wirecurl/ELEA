pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Asks how to keep light and colour of a photo as a preset. Stays open until the server has it.
AppDialog {
    id: root

    // The names of those there are.
    property list<string> groups
    // Whether anything is left of light and colour without exposure and white balance.
    property bool hasMoreThanExposure: false
    // Why it was not saved.
    property string problem

    readonly property string group: {
        const choice = groupBox.choices[groupBox.currentIndex]
        return choice === undefined || choice.value === "none" ? "" : choice.value === "new" ? newGroup.text.trim() : choice.label
    }

    signal chosen(string name, string group, bool whole)

    title: qsTr("Save as preset")
    acceptText: qsTr("Save")
    acceptable: !busy && name.text.trim() !== "" && (!newGroup.visible || newGroup.text.trim() !== "")
    waits: true
    onAboutToShow: {
        name.clear()
        newGroup.clear()
        groupBox.currentIndex = 0
        whole.checked = !root.hasMoreThanExposure
        root.problem = ""
    }
    onOpened: name.forceActiveFocus()
    onApplied: {
        root.problem = ""
        root.chosen(name.text.trim(), root.group, whole.checked)
    }

    component Caption: Label {
        color: Theme.secondaryText
        font.pixelSize: 13
    }

    // As long as the server takes.
    component Name: TextField {
        Layout.fillWidth: true
        font.pixelSize: 14
        maximumLength: 100
        onAccepted: if (root.acceptable) root.applied()
    }

    contentItem: ColumnLayout {
        spacing: 6

        Label {
            Layout.preferredWidth: 380
            Layout.bottomMargin: 8
            text: qsTr("Keeps the light and colour of this photo, to use them on others. Crop and rotation are not part of it.")
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 14
        }
        Caption { text: qsTr("Name") }
        Name {
            id: name
            objectName: "presetName"
            Accessible.name: qsTr("Name")
        }
        Caption {
            Layout.topMargin: 8
            text: qsTr("Group")
        }
        ComboBox {
            id: groupBox
            objectName: "presetGroup"
            readonly property var choices: [
                { value: "none", label: qsTr("No group") },
                ...root.groups.map(group => ({ value: "group:" + group, label: group })),
                { value: "new", label: qsTr("New group…") }
            ]
            Layout.fillWidth: true
            font.pixelSize: 14
            textRole: "label"
            valueRole: "value"
            model: choices
            Accessible.name: qsTr("Group")
            onActivated: index => {
                if (groupBox.choices[index].value === "new")
                    newGroup.forceActiveFocus()
            }
        }
        Name {
            id: newGroup
            objectName: "presetNewGroup"
            visible: groupBox.currentIndex === groupBox.choices.length - 1
            placeholderText: qsTr("Name of the group")
            Accessible.name: qsTr("Name of the group")
        }
        Switch {
            id: whole
            objectName: "presetWhole"
            Layout.topMargin: 8
            leftPadding: 0
            enabled: root.hasMoreThanExposure
            font.pixelSize: 14
            text: qsTr("With exposure and white balance")
            Accessible.description: hint.text
        }
        Label {
            id: hint
            Layout.preferredWidth: 380
            text: qsTr("They usually fit only the photo they were made for.")
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 13
        }
        Label {
            objectName: "presetProblem"
            Layout.preferredWidth: 380
            Layout.topMargin: 8
            visible: text !== ""
            text: root.problem
            wrapMode: Text.Wrap
            color: Theme.danger
            font.pixelSize: 14
            Accessible.role: Accessible.AlertMessage
        }
    }
}
