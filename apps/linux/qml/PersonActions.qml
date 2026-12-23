import QtQuick
import Elea

// What can be done with people and their faces, with the dialogs that ask first. A person is a map as in
// Library.people, a face one as in AssetInfo.faces.
Item {
    id: root

    readonly property alias people: persons

    // What was done, and what People.undo takes to take it back; empty when nothing does.
    signal told(string text, string undo)
    // Somebody became one with somebody else.
    signal merged(string id, string into)

    function nameOf(person: var): string {
        return (person?.name ?? "") !== "" ? person.name : qsTr("Unnamed")
    }

    // Undefined when it could not be done, which the library tells.
    function done(undo: var, text: string): bool {
        if (undo === undefined)
            return false
        if (undo !== "")
            root.told(text, undo)
        return true
    }

    function rename(person: var, name: string) {
        root.done(persons.rename(person.id, name), name !== "" ? qsTr("Named %1").arg(name) : qsTr("Name removed"))
    }

    function toggleHidden(person: var) {
        root.done(persons.hide(person.id, !person.hidden),
                  person.hidden ? qsTr("Person shown again") : qsTr("Person hidden"))
    }

    // The first stays, with the name of either.
    function merge(into: var, other: var): bool {
        const done = root.done(persons.merge(into.id, other.id), qsTr("Merged with %1").arg(root.nameOf(into)))
        if (done)
            root.merged(other.id, into.id)
        return done
    }

    function setCover(id: string, face: string) {
        if (persons.setCover(id, face))
            root.told(qsTr("Cover photo changed"), "")
    }

    function askName(person: var) {
        dialog.ask({ title: person.name === "" ? qsTr("Who is this?") : qsTr("Rename person"), name: person.name,
                     face: person.cover, shared: person.shared, except: person.id, confirms: true },
                   other => root.merge(other, person), name => root.rename(person, name))
    }

    function askMerge(person: var) {
        dialog.ask({ title: qsTr("Who is the same person?"), face: person.cover, shared: person.shared,
                     description: qsTr("The photos of both are shown under the name of the person you choose. You can undo this."),
                     except: person.id, confirms: true },
                   other => root.merge(other, person), null)
    }

    function askCover(person: var) {
        coverDialog.person = person.id
        coverDialog.name = root.nameOf(person)
        coverDialog.cover = person.cover
        coverDialog.faces = persons.facesOf(person.id)
        coverDialog.open()
    }

    // The photos with these keys show somebody else than the person.
    function rejectPhotos(person: var, keys: var): bool {
        return root.done(persons.rejectIn(person.id, keys),
                         qsTr("%Ln photo(s) removed from this person", "", keys.length))
    }

    function askPhotos(person: var, keys: var, done: var) {
        const given = (undo, name) => {
            if (root.done(undo, qsTr("%Ln photo(s) given to %1", "", keys.length).arg(name)))
                done()
        }
        dialog.ask({ title: qsTr("Who is it?"), description: qsTr("Who is in these %Ln photo(s) instead?", "", keys.length),
                     shared: person.shared, except: person.id },
                   other => given(persons.assignFrom(person.id, keys, other.id), other.name),
                   name => given(persons.createFrom(person.id, keys, name), name))
    }

    function assignFaces(person: var, faces: var, text: string): bool {
        return root.done(persons.assign(person.id, faces), text)
    }

    function rejectFaces(person: var, faces: var, text: string): bool {
        return root.done(persons.reject(person.id, faces), text)
    }

    // The server is right about who it may be.
    function confirmFace(face: var): bool {
        return root.assignFaces({ id: face.suggested }, [face.id], qsTr("Given to %1").arg(face.suggestedName))
    }

    // The face is not that of the person, whose name is empty when nobody gave them one.
    function rejectFace(face: var, person: string, name: string): bool {
        return root.rejectFaces({ id: person }, [face.id], name !== "" ? qsTr("This is not %1").arg(name)
                                                                       : qsTr("Face removed from this person"))
    }

    function dismissFace(face: var): bool {
        return root.done(persons.dismiss(face.id), face.drawn ? qsTr("Frame removed") : qsTr("Not a face, removed"))
    }

    // To a place in the picture `geometry` names, both as in AssetInfo.
    function moveFace(face: var, place: rect, geometry: string): bool {
        return root.done(persons.move(face.id, place, geometry), qsTr("Frame moved"))
    }

    // Asks who is in a new frame, and calls `done` once somebody is.
    function askNewFace(key: real, place: rect, geometry: string, done: var) {
        const added = undo => {
            if (root.done(undo, qsTr("Added to the photo")))
                done()
        }
        dialog.ask({ title: qsTr("Who is this?"), shared: Library.whereabouts([key]).shared, except: "" },
                   person => added(persons.add(key, place, geometry, person.id, "")),
                   name => added(persons.add(key, place, geometry, "", name)))
    }

    function keepApart(one: var, other: var): bool {
        return root.done(persons.keepApart(one.id, other.id), qsTr("They stay two people"))
    }

    // A group nobody named yet is named as a whole; a face that is in none, or in the wrong one, on its own.
    function askFace(face: var, shared: bool) {
        const group = face.person !== "" && face.name === ""
        dialog.ask({ title: qsTr("Who is this?"), face: face.id, shared: shared, except: face.person, confirms: group },
                   other => {
                       if (group)
                           root.merge(other, { id: face.person, name: "" })
                       else
                           root.assignFaces(other, [face.id], qsTr("Given to %1").arg(other.name))
                   },
                   name => {
                       if (group)
                           root.rename({ id: face.person }, name)
                       else
                           root.done(persons.create([face.id], name), qsTr("Named %1").arg(name))
                   })
    }

    People {
        id: persons
        library: Library
    }

    PersonDialog {
        id: dialog
        names: persons

        property var takePerson: null
        property var takeName: null

        function ask(about: var, takePerson: var, takeName: var) {
            dialog.title = about.title
            dialog.description = about.description ?? ""
            dialog.name = about.name ?? ""
            dialog.face = about.face ?? ""
            dialog.confirms = about.confirms ?? false
            dialog.people = persons.choices(about.shared, about.except)
            dialog.takesNames = takeName !== null
            dialog.takePerson = takePerson
            dialog.takeName = takeName
            dialog.open()
        }

        onPersonChosen: person => dialog.takePerson(person)
        onNameChosen: name => dialog.takeName(name)
    }

    CoverDialog {
        id: coverDialog
        property string person
        onChosen: face => root.setCover(coverDialog.person, face)
    }
}
