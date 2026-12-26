pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Corrects what photos were recognised as, also while the server cannot be reached.
Item {
    id: root

    readonly property bool offered: Library.recognises && !Library.readOnly

    // What was done, and what Library.undoContents takes to take it back.
    signal corrected(string text, string undo)

    // Whether it can be said what a photo shows, which nobody can of a video or of what others show through an album.
    function knows(key: real): bool {
        return root.offered && Library.contents(key) !== undefined
    }

    function denial(content: int): string {
        switch (content) {
        case Library.Content.Document: return qsTr("Not a document")
        case Library.Content.Receipt: return qsTr("Not a receipt")
        case Library.Content.Handwriting: return qsTr("No handwriting")
        default: return qsTr("Not an illustration")
        }
    }

    // Takes photos out of the collection called `name`; whether that could be queued. Untyped, as QML has no type for
    // the 64-bit keys.
    function deny(keys, content: int, name: string): bool {
        const done = Library.denyContent(keys, content)
        if (done === undefined)
            return false
        if (done.count > 0)
            root.corrected(qsTr("%Ln photo(s) taken out of “%1”.", "", done.count).arg(name), done.undo)
        return true
    }

    function ask(key: real, done: var) {
        const contents = Library.contents(key)
        // It is gone.
        if (contents === undefined)
            return
        dialog.done = done
        dialog.active = true;
        (dialog.item as ContentsDialog).ask(key, contents)
    }

    // Made when first asked for, as every timeline has it.
    Loader {
        id: dialog
        // Called once it is corrected.
        property var done: null
        active: false
        sourceComponent: ContentsDialog {
            objectName: "contentsDialog"
            onAccepted: {
                const corrected = Library.recognise(key, shown)
                if (corrected === undefined)
                    return
                dialog.done()
                if (corrected.count > 0)
                    root.corrected(qsTr("Changed what the photo is recognised as."), corrected.undo)
            }
        }
    }
}
