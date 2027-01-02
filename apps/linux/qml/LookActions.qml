pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Lays a look or a preset over photos, with the dialog that asks for it.
Item {
    id: root

    required property Assets assets
    // Called once some of the photos have it.
    property var finish: null

    signal told(string text)
    // Library.undoEdits(undo) takes it back.
    signal edited(string text, string undo)

    // Untyped: QML has no type for the 64-bit keys.
    function ask(keys: var, done: var) {
        root.finish = done
        laying.ask(keys)
        root.choose()
    }

    // For what the run is for.
    function choose() {
        if (laying.count === 0) {
            root.told(laying.later > 0 ? Library.describeRefused(Library.Problem.LaterEdit) : qsTr("A look can only be laid over photos."))
            return
        }
        dialog.active = true;
        (dialog.item as LookDialog).ask()
    }

    LookRun {
        id: laying
        objectName: "lookRun"
        library: Library
        onSaved: (count, undo) => {
            root.edited(qsTr("%Ln photo(s) changed.", "", count), undo)
            root.finish()
        }
    }

    // Made when first asked for: every timeline has these.
    Loader {
        id: dialog
        active: false
        sourceComponent: LookDialog {
            objectName: "lookDialog"
            run: laying
            assets: root.assets
            onUnchanged: root.told(qsTr("Nothing changed."))
        }
    }
}
