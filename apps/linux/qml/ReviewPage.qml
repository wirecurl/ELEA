pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// What the server is not sure about: whether two people are one, and whether some faces are somebody's. It changes
// nothing without an answer.
LibraryPage {
    id: root

    property string backTitle
    // What People.suggestedFaces and People.alike hold.
    property var suggestedFaces: actions.people.suggestedFaces
    property var alike: actions.people.alike
    // The faces picked per person, kept while other answers change the list. A question answered waits here until the
    // server no longer asks it.
    property var picked: ({})
    property var answered: ({})

    signal back()

    function pickedOf(suggested: var): var {
        const picked = root.picked[suggested.person.id] ?? []
        return suggested.faces.filter(face => picked.includes(face))
    }

    function togglePicked(id: string, face: string) {
        const picked = root.picked[id] ?? []
        const others = picked.filter(other => other !== face)
        root.picked = Object.assign({}, root.picked, { [id]: others.length < picked.length ? others : [...picked, face] })
    }

    function answer(key: string, done: bool) {
        if (done)
            root.answered = Object.assign({}, root.answered, { [key]: true })
    }

    title: qsTr("Is this the same person?")

    PersonActions {
        id: actions
        people.question: root.current ? People.Question.Suggestions : People.Question.Nothing
        onTold: (text, undo) => root.told(text, undo)
    }

    Connections {
        target: actions.people
        function onAnswered() {
            if (actions.people.status === People.Status.Ready)
                root.answered = ({})
        }
    }

    component Group: Rectangle {
        default property alias content: list.data
        width: parent ? parent.width : 0
        height: list.implicitHeight + 40
        radius: 14
        color: Qt.rgba(1, 1, 1, 0.05)

        Column {
            id: list
            x: 20
            y: 20
            width: parent.width - 40
            spacing: 16
        }
    }

    component Heading: Label {
        wrapMode: Text.Wrap
        color: Theme.text
        font.pixelSize: 18
        font.weight: Font.Bold
        font.letterSpacing: -0.3
    }

    component Detail: Label {
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 14
    }

    component Answers: Row {
        id: answers
        required property string yes
        required property string no

        signal answered(bool yes)

        spacing: 8

        IconButton {
            text: answers.yes
            fill: enabled ? Theme.accent : Theme.control
            hoverFill: Qt.lighter(Theme.accent, 1.15)
            onClicked: answers.answered(true)
        }
        IconButton {
            text: answers.no
            fill: Theme.control
            onClicked: answers.answered(false)
        }
    }

    Flickable {
        id: scroll
        anchors.fill: parent
        topMargin: Theme.headerHeight + 16
        bottomMargin: 130
        contentHeight: content.implicitHeight
        boundsBehavior: Flickable.StopAtBounds
        focus: true
        ScrollBar.vertical: PageScrollBar {}
        Keys.onUpPressed: scroll.flick(0, 600)
        Keys.onDownPressed: scroll.flick(0, -600)

        SmoothScroll { flickable: scroll }

        Column {
            id: content
            anchors.horizontalCenter: parent.horizontalCenter
            width: Math.min(720, parent.width - 2 * Theme.margin)
            spacing: 16
            visible: root.suggestedFaces.length + root.alike.length > 0

            Detail {
                width: parent.width
                text: qsTr("The server is not sure about these. It changes nothing without your answer.")
            }

            Repeater {
                model: root.alike

                Group {
                    id: pair
                    required property var modelData
                    readonly property string key: modelData.one.id + modelData.other.id
                    // The one with a name stays, or with more photos.
                    readonly property bool otherStays: {
                        const one = modelData.one, other = modelData.other
                        return (one.name === "") !== (other.name === "") ? one.name === "" : other.count > one.count
                    }
                    readonly property var kept: otherStays ? modelData.other : modelData.one
                    readonly property var merged: otherStays ? modelData.one : modelData.other

                    enabled: !root.answered[key]
                    opacity: enabled ? 1 : 0.5

                    Heading {
                        width: parent.width
                        text: qsTr("One and the same?")
                    }
                    Row {
                        spacing: 16

                        Repeater {
                            model: [pair.kept, pair.merged]

                            Card {
                                id: person
                                required property var modelData
                                width: 140
                                round: true
                                source: person.modelData.cover !== "" ? "image://asset/face/" + person.modelData.cover : ""
                                caption: actions.nameOf(person.modelData)
                                detail: qsTr("%Ln photo(s)", "", person.modelData.count)
                                onClicked: root.opened(Assets.Person, person.modelData.id, caption)
                            }
                        }
                    }
                    Answers {
                        yes: qsTr("Yes, merge")
                        no: qsTr("No, two people")
                        onAnswered: yes => root.answer(pair.key, yes ? actions.merge(pair.kept, pair.merged)
                                                                     : actions.keepApart(pair.kept, pair.merged))
                    }
                }
            }

            Repeater {
                model: root.suggestedFaces

                Group {
                    id: question
                    required property var modelData
                    readonly property var person: modelData.person
                    readonly property var picked: root.pickedOf(modelData)
                    // The answer is for those picked, or for all shown while none is.
                    readonly property var faces: picked.length > 0 ? picked : modelData.faces
                    readonly property string name: actions.nameOf(person)

                    enabled: !root.answered[person.id]
                    opacity: enabled ? 1 : 0.5

                    Row {
                        width: parent.width
                        spacing: 16

                        AbstractButton {
                            id: opener
                            width: 64
                            height: 64
                            Accessible.name: question.name
                            onClicked: root.opened(Assets.Person, question.person.id, question.name)
                            contentItem: Face { face: question.person.cover }

                            Rectangle {
                                anchors.fill: parent
                                radius: width / 2
                                color: "transparent"
                                border.width: opener.visualFocus ? 3 : 0
                                border.color: Theme.accent
                            }
                        }
                        Column {
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width - 64 - parent.spacing
                            spacing: 2

                            Heading {
                                width: parent.width
                                text: qsTr("Is this %1?").arg(question.name)
                            }
                            Detail {
                                width: parent.width
                                text: qsTr("%Ln similar face(s)", "", question.modelData.count)
                            }
                        }
                    }
                    Flow {
                        width: parent.width
                        spacing: 4

                        Repeater {
                            model: question.modelData.faces

                            FaceButton {
                                required property string modelData
                                required property int index
                                width: 88
                                face: modelData
                                number: index + 1
                                checkable: true
                                checked: question.picked.includes(modelData)
                                onClicked: {
                                    root.togglePicked(question.person.id, modelData)
                                    checked = Qt.binding(() => question.picked.includes(modelData))
                                }
                            }
                        }
                    }
                    Answers {
                        yes: question.picked.length > 0 ? qsTr("Yes, the %Ln chosen", "", question.picked.length)
                                                        : qsTr("Yes, all %Ln", "", question.faces.length)
                        no: question.picked.length > 0 ? qsTr("No, not the %Ln chosen", "", question.picked.length)
                                                       : qsTr("No, none of the %Ln", "", question.faces.length)
                        onAnswered: yes => {
                            const faces = question.faces
                            root.answer(question.person.id,
                                        yes ? actions.assignFaces(question.person, faces, qsTr("%Ln face(s) given to %1", "", faces.length).arg(question.name))
                                            : actions.rejectFaces(question.person, faces, qsTr("%Ln face(s) are not %1", "", faces.length).arg(question.name)))
                        }
                    }
                }
            }
        }
    }

    Column {
        anchors.centerIn: parent
        width: Math.min(420, parent.width - 2 * Theme.margin)
        spacing: 10
        visible: !content.visible

        BusyIndicator {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: running
            running: actions.people.status === People.Status.Asking
        }
        Label {
            width: parent.width
            visible: actions.people.status === People.Status.Ready
            horizontalAlignment: Text.AlignHCenter
            text: qsTr("Nothing to review")
            color: Theme.text
            font.pixelSize: 20
            font.weight: Font.Bold
        }
        Detail {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: {
                switch (actions.people.status) {
                case People.Status.Ready: return qsTr("New suggestions show up here when faces look like somebody you know.")
                case People.Status.Failed: return Library.describeLive(actions.people.problem)
                default: return ""
                }
            }
        }
    }

    HeaderGlass {
        width: parent.width
        height: Theme.headerHeight
        content: scroll
        ground: root.ground
    }

    IconButton {
        id: backButton
        x: 16
        y: (Theme.headerHeight - height) / 2
        height: 44
        iconName: "back"
        text: root.backTitle
        onClicked: root.back()
    }

    PageTitle {
        x: backButton.x + backButton.width + 12
        y: (Theme.headerHeight - height) / 2
        title: root.title
    }

    LibraryFilterButton {
        anchors.right: parent.right
        anchors.rightMargin: Theme.margin + root.accountSpace
        y: (Theme.headerHeight - height) / 2
        visible: Library.hasSharedLibrary
    }

    Shortcut { sequences: [StandardKey.Cancel]; enabled: root.current; onActivated: root.back() }
}
