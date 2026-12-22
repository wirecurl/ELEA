package android.database

/** Android's own in the tests, where the one of the SDK's stubs would drop the message. */
open class SQLException : RuntimeException {
    constructor() : super()
    constructor(message: String?) : super(message)
    constructor(message: String?, cause: Throwable?) : super(message, cause)
}
