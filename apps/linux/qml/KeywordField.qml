pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Takes a keyword that photos do not have yet, and offers those of other photos.
Column {
    id: root

    // Those they have.
    required property list<string> taken

    signal added(string keyword)
    // Return was pressed with nothing typed.
    signal finished()

    function reset() {
        field.clear()
        offer.used = Library.keywords()
    }

    function edit() {
        field.forceActiveFocus()
    }

    function pass(keyword: string) {
        field.clear()
        root.added(keyword)
    }

    width: 400
    spacing: 12

    KeywordOffer {
        id: offer
        taken: root.taken
        typed: field.text
    }

    AppTextField {
        id: field
        objectName: "keywordField"
        width: parent.width
        placeholderText: qsTr("Add a keyword")
        Accessible.name: placeholderText
        onAccepted: {
            if (offer.whole !== "")
                root.pass(offer.whole)
            else if (field.text.trim() === "")
                root.finished()
        }
    }
    Flow {
        width: parent.width
        visible: offer.known.length > 0 || offer.fresh !== ""
        spacing: 6

        Repeater {
            model: offer.known

            KeywordChip {
                id: known
                required property string modelData
                objectName: "knownKeyword"
                text: known.modelData
                onClicked: root.pass(known.modelData)
            }
        }
        KeywordChip {
            objectName: "newKeyword"
            visible: offer.fresh !== ""
            iconName: "plus"
            text: qsTr("Add “%1”").arg(offer.fresh)
            onClicked: root.pass(offer.fresh)
        }
    }
}
