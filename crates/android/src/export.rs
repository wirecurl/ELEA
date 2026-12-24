//! The way into Rust from Kotlin.

/// Exports functions as static methods of a Kotlin class. Kotlin gets an error as well as a panic as a
/// `RuntimeException`; a panic that left the function would end the app.
macro_rules! exported {
    ($class:literal $(
        $(#[$attribute:meta])*
        fn $name:ident<$local:lifetime>($env:ident $(, $argument:ident: $type:ty)* $(,)?) -> $result:ty $body:block
    )+) => {$(
        $(#[$attribute])*
        #[jni::jni_mangle($class)]
        pub fn $name<$local>(
            mut env: jni::EnvUnowned<$local>,
            _class: jni::objects::JClass<$local>
            $(, $argument: $type)*
        ) -> $result {
            env.with_env(|$env| -> Result<$result, $crate::Error> { $body })
                .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
        }
    )+};
}

pub(crate) use exported;
