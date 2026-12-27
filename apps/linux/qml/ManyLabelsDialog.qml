pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The stars and keywords of several photos. Nothing changes before it is saved.
AppDialog {
    id: root

    // What was done, and what Library.undoLabels takes to take it back.
    signal relabelled(int count, string undo)

    // Untyped, as QML has no type for the 64-bit keys.
    function ask(keys) {
        draft.read(keys)
        // They are gone.
        if (draft.photos > 0)
            root.open()
    }

    title: qsTr("Stars and keywords")
    acceptText: qsTr("Save")
    acceptable: draft.changes
    onAboutToShow: field.reset()
    onOpened: field.edit()
    onAccepted: {
        const done = draft.save()
        if (done !== undefined && done.count > 0)
            root.relabelled(done.count, done.undo)
    }

    LabelDraft {
        id: draft
        library: Library
    }

    contentItem: Column {
        spacing: 12

        Paragraph {
            width: 400
            text: draft.photos === 1 ? qsTr("What you do not change stays as it is.")
                                     : qsTr("For %Ln item(s). What you do not change stays as it is on each.", "", draft.photos)
        }
        StarsFilter {
            stars: Math.max(draft.stars, 0)
            unrated: draft.stars === 0
            onChosen: (stars, unrated) => draft.chooseStars(stars, unrated)
        }
        AppLabel {
            objectName: "starsNote"
            width: 400
            visible: text !== ""
            text: draft.starsNote
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 13
        }
        ListView {
            id: list
            objectName: "sharedKeywords"
            width: 400
            // The rest of the dialog takes 460 of the window at most.
            height: Math.min(contentHeight, 264, Math.max(96, (root.parent?.height ?? 0) - 460))
            visible: count > 0
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: draft
            ScrollBar.vertical: ScrollBar {}

            delegate: CheckDelegate {
                id: choice
                required property int index
                required property string name
                required property int mark
                required property string note

                objectName: "sharedKeyword"
                width: list.width
                leftPadding: 10
                rightPadding: 10
                verticalPadding: 6
                spacing: 12
                text: choice.name
                tristate: true
                checkState: choice.mark
                Accessible.name: choice.text
                Accessible.description: choice.note
                nextCheckState: () => {
                    draft.toggle(choice.index)
                    return choice.checkState
                }

                indicator: CheckMark {
                    x: choice.leftPadding
                    y: (choice.height - height) / 2
                    checkState: choice.checkState
                }
                contentItem: Column {
                    leftPadding: choice.indicator.width + choice.spacing

                    AppLabel {
                        width: parent.width - parent.leftPadding
                        text: choice.text
                        elide: Text.ElideRight
                        color: Theme.text
                        font.pixelSize: 14
                        font.weight: Font.Medium
                    }
                    AppLabel {
                        width: parent.width - parent.leftPadding
                        visible: text !== ""
                        text: choice.note
                        elide: Text.ElideRight
                        color: Theme.secondaryText
                        font.pixelSize: 13
                    }
                }
                background: Rectangle {
                    radius: 10
                    color: choice.hovered || choice.visualFocus ? Theme.controlHover : "transparent"
                }
            }
        }
        KeywordField {
            id: field
            taken: draft.keywords
            onAdded: keyword => {
                draft.add(keyword)
                list.positionViewAtEnd()
            }
            onFinished: {
                if (draft.changes)
                    root.accept()
            }
        }
    }
}
