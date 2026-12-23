pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Asks who somebody is: one of the people of the library, or a new name. A name somebody has already leads to the
// question whether it is the same person.
AppDialog {
    id: root

    // Compares names.
    required property People names
    property string description
    // The face it is about; empty without one.
    property string face
    // Who it may be, as People.choices gives them.
    property var people: []
    // The name to start from.
    property string name
    // Whether a new name is an answer as well.
    property bool takesNames: true
    // Asks before taking somebody even when they were picked from the list, as when two become one.
    property bool confirms: false

    // What the list is narrowed by; choosing from it leaves the list as it is.
    property string typed
    property var picked: null
    readonly property var offered: root.people.filter(person => root.names.fold(person.name).includes(root.names.fold(root.typed)))
    readonly property int pickedIndex: root.offered.findIndex(person => person.id === root.picked?.id)
    readonly property var namesakes: root.people.filter(person => root.names.fold(person.name) === root.names.fold(field.text))

    signal personChosen(var person)
    signal nameChosen(string name)

    function pick(index: int) {
        if (index < 0 || index >= root.offered.length)
            return
        root.picked = root.offered[index]
        field.text = root.picked.name
        list.positionViewAtIndex(index, ListView.Contain)
    }

    acceptText: root.takesNames ? qsTr("Save") : qsTr("Continue")
    acceptable: root.picked !== null || root.namesakes.length > 0 || (root.takesNames && field.text.trim() !== "")
    onAboutToShow: {
        root.typed = root.name
        root.picked = null
        field.text = root.name
    }
    onOpened: {
        field.forceActiveFocus()
        field.selectAll()
    }
    onAccepted: {
        const picked = root.picked
        if (picked !== null && !root.confirms) {
            root.personChosen(picked)
        } else if (picked !== null || root.namesakes.length > 0) {
            same.people = picked !== null ? [picked] : root.namesakes
            same.orElse = picked === null && root.takesNames
            same.open()
        } else {
            root.nameChosen(field.text.trim())
        }
    }

    contentItem: Column {
        spacing: 14

        Label {
            width: 400
            visible: text !== ""
            text: root.description
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 14
        }

        Row {
            spacing: 14

            Face {
                width: 56
                height: 56
                visible: root.face !== ""
                face: root.face
            }
            TextField {
                id: field
                anchors.verticalCenter: parent.verticalCenter
                width: 400 - (root.face !== "" ? 56 + parent.spacing : 0)
                font.pixelSize: 14
                // As long as the server takes.
                maximumLength: 100
                placeholderText: root.takesNames ? qsTr("Name or person") : qsTr("Find a person")
                Accessible.name: placeholderText
                onTextEdited: {
                    root.typed = text
                    root.picked = null
                }
                onAccepted: if (root.acceptable) root.accept()
                Keys.onDownPressed: root.pick(root.pickedIndex + 1)
                Keys.onUpPressed: root.pick(root.pickedIndex - 1)
            }
        }

        ListView {
            id: list
            width: 400
            height: Math.min(contentHeight, 270)
            visible: count > 0
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: root.offered
            ScrollBar.vertical: ScrollBar {}

            delegate: PersonDelegate {
                required property var modelData
                required property int index
                width: list.width
                person: modelData
                checked: root.picked?.id === modelData.id
                onClicked: root.pick(index)
            }
        }

        Label {
            width: 400
            visible: !root.takesNames && list.count === 0
            text: qsTr("Nobody with this name")
            color: Theme.secondaryText
            font.pixelSize: 14
        }
    }

    SamePersonDialog {
        id: same
        onSame: person => root.personChosen(person)
        onSomebodyElse: root.nameChosen(field.text.trim())
    }
}
