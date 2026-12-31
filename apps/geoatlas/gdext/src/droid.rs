//! `com.kbve.geoatlas.Core` in Kotlin.

use geoatlas_core::offer::Said;
use jni::{
    JNIEnv,
    objects::{JClass, JObject, JObjectArray, JString},
    sys::{jdouble, jint, jlong, jobject},
};

use crate::shift;

#[unsafe(no_mangle)]
extern "system" fn Java_com_kbve_geoatlas_Core_open(mut env: JNIEnv, _: JClass, dir: JString) {
    if let Ok(dir) = env.get_string(&dir) {
        let dir: String = dir.into();
        if let Err(e) = shift::open(dir.as_ref()) {
            let _ = env.throw_new("java/io/IOException", e.to_string());
        }
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_kbve_geoatlas_Core_fix(
    _: JNIEnv,
    _: JClass,
    lat: jdouble,
    lon: jdouble,
    accuracy: jdouble,
    ms: jlong,
) {
    shift::fix(lat, lon, accuracy, ms);
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_kbve_geoatlas_Core_flush(_: JNIEnv, _: JClass) {
    shift::flush();
}

/// The title and text of a new offer's notice, nothing in the array when the
/// last one must go, else null.
#[unsafe(no_mangle)]
extern "system" fn Java_com_kbve_geoatlas_Core_screen(
    mut env: JNIEnv,
    _: JClass,
    lines: JObjectArray,
    ms: jlong,
    zone_min: jint,
) -> jobject {
    screen(&mut env, &lines, ms, zone_min)
        .ok()
        .flatten()
        .unwrap_or(std::ptr::null_mut())
}

fn screen(
    env: &mut JNIEnv,
    lines: &JObjectArray,
    ms: i64,
    zone_min: i32,
) -> jni::errors::Result<Option<jobject>> {
    let mut text: Vec<String> = Vec::new();
    for i in 0..env.get_array_length(lines)? {
        let line = env.get_object_array_element(lines, i)?;
        let line = env.auto_local(JString::from(line));
        text.push(env.get_string(&line)?.into());
    }
    let text: Vec<&str> = text.iter().map(String::as_str).collect();
    let notice = shift::change(|s| {
        s.zone_min = zone_min;
        match s.screen(&text, ms) {
            Said::Nothing => None,
            Said::Gone => Some(Vec::new()),
            Said::New(offer) => Some(<[String; 2]>::from(s.notice(&offer, ms)).to_vec()),
        }
    });
    let Some(notice) = notice.flatten() else {
        return Ok(None);
    };
    let out = env.new_object_array(notice.len() as i32, "java/lang/String", JObject::null())?;
    for (i, s) in notice.iter().enumerate() {
        let s = env.new_string(s)?;
        env.set_object_array_element(&out, i as i32, s)?;
    }
    Ok(Some(out.into_raw()))
}
