import QtQuick
import Elea

// Copies the light and colour of a photo and gives them to others. All of it takes the photos among what was picked,
// untyped as QML has no type for the 64-bit keys.
QtObject {
    id: root

    // How the keys for it are called.
    required property string copyKey
    required property string pasteKey

    signal told(string text)
    // Library.undoEdits(undo) takes it back.
    signal edited(string text, string undo)

    // Why they cannot be copied; empty when they can.
    function copyRefusal(photos: var): string {
        return photos.length === 0 ? qsTr("Videos have no settings for light and colour.")
               : photos.length > 1 ? qsTr("Light and colour can only be copied from a single photo.") : ""
    }

    // Why nothing can be pasted; empty when it can.
    function pasteRefusal(photos: var): string {
        return photos.length === 0 ? qsTr("Videos have no settings for light and colour.")
               : !Library.hasCopiedColour() ? qsTr("Copy light and colour from a photo first (%1).").arg(root.copyKey) : ""
    }

    function copy(photos: var) {
        const refusal = root.copyRefusal(photos)
        if (refusal !== "") {
            root.told(refusal)
            return
        }
        const copied = Library.copyColour(photos[0])
        if (copied !== undefined)
            root.told(copied ? qsTr("Light and colour copied. Paste them into other photos with %1 or from their menu.").arg(root.pasteKey)
                             : qsTr("This photo has no light and colour of its own to copy."))
    }

    // `others` is how many were picked that only others can edit.
    function paste(photos: var, others: int) {
        const refusal = root.pasteRefusal(photos)
        if (refusal !== "") {
            root.told(refusal)
            return
        }
        const done = Library.pasteColour(photos)
        if (done === undefined)
            return
        const text = done.count > 0 ? qsTr("%Ln photo(s) changed.", "", done.count) : qsTr("Nothing changed.")
        root.edited(others > 0 ? text + " " + qsTr("%Ln item(s) from others stayed as they were.", "", others) : text, done.undo)
    }
}
