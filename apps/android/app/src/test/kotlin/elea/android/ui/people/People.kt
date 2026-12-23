package elea.android.ui.people

import elea.store.Person
import elea.store.PersonSummary

/** Somebody with a [name], if any, whose id is the name unless there is another [id]. */
internal fun person(
    name: String?,
    id: String = name.orEmpty(),
    count: Int = 1,
    hidden: Boolean = false,
    shared: Boolean = false,
) = PersonSummary(Person(id, name, hidden, shared), count, face = null)
