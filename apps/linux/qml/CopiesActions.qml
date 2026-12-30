pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Dialogs
import Elea

// Copies of photos and videos to pass on: asks how they are to be and where they go, and tells how far they are.
Item {
    id: root

    // Where files were exported to last.
    required property url folder
    // As many as the server takes at a time.
    readonly property int most: 500

    // Untyped: QML has no type for the 64-bit keys.
    property var keys: []
    // Called once it is known where the copies go.
    property var begin: null

    // The user chose another folder.
    signal folderChosen(url folder)

    function ask(assets: Assets, keys: var, begin: var) {
        const indices = keys.map(key => assets.indexOfKey(key))
        root.keys = keys
        root.begin = begin
        choices.active = true
        progress.active = true;
        (choices.item as CopiesDialog).ask(keys, indices.filter(index => assets.isVideo(index)).length,
                                           indices.filter(index => assets.isLivePhoto(index)).length)
    }

    function chooseTarget() {
        const name = run.suggestedName
        if (name === "") {
            folderDialog.currentFolder = root.folder
            folderDialog.open()
        } else {
            fileDialog.currentFolder = root.folder
            fileDialog.selectedFile = root.folder + "/" + encodeURIComponent(name)
            fileDialog.open()
        }
    }

    function save(target: url, folder: url) {
        root.folderChosen(folder)
        run.save(target)
        root.begin()
    }

    // Without a folder.
    function leave() {
        if (run.status === Copying.Status.Done)
            (progress.item as CopiesProgressDialog).open()
        else
            run.cancel()
    }

    // What is saved already does not come again.
    function goOn() {
        switch (run.problem) {
        case Library.Problem.ServerFull:
        case Library.Problem.CopiesTooLarge:
        case Library.Problem.VersionGone:
            (choices.item as CopiesDialog).open()
            break
        case Library.Problem.DiskFull:
        case Library.Problem.FolderForbidden:
        case Library.Problem.FolderGone:
            root.chooseTarget()
            break
        default:
            run.saveAgain()
        }
    }

    Copying {
        id: run
        objectName: "copying"
        library: Library
        onStatusChanged: {
            const told = progress.item as CopiesProgressDialog
            switch (status) {
            case Copying.Status.Ordered:
                (choices.item as CopiesDialog).close()
                root.chooseTarget()
                break
            case Copying.Status.Saving:
            case Copying.Status.Done:
                told.open()
                break
            case Copying.Status.None:
                told.close()
            }
        }
    }

    FolderDialog {
        id: folderDialog
        title: qsTr("Save Copies")
        acceptLabel: qsTr("Save")
        onAccepted: root.save(selectedFolder, selectedFolder)
        onRejected: root.leave()
    }

    FileDialog {
        id: fileDialog
        title: qsTr("Save Copy")
        fileMode: FileDialog.SaveFile
        // A file that is there is never replaced.
        options: FileDialog.DontConfirmOverwrite
        onAccepted: root.save(selectedFile, selectedFile.toString().replace(/\/[^/]*$/, ""))
        onRejected: root.leave()
    }

    // Made when first asked for: every timeline has these.
    Loader {
        id: choices
        active: false
        sourceComponent: CopiesDialog {
            objectName: "copiesDialog"
            copying: run
        }
    }
    Loader {
        id: progress
        active: false
        sourceComponent: CopiesProgressDialog {
            objectName: "copiesProgressDialog"
            copying: run
            single: (choices.item as CopiesDialog)?.single ?? false
            onRetried: root.goOn()
        }
    }
}
