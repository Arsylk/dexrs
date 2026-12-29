//! `JSONObject`, `JSONArray`, `Bundle`, `Intent`, and `Uri` sandbox models.

use super::{
    AndroidObj, BTreeMap, BoxKind, EvalResult, EvalValue, Evaluator, JsonValue,
    MAX_ANDROID_JSON_NODES, Obj, ObjId, ParsedUri, Reason, Refusal, bytes_to_lower_hex,
    count_json_nodes, count_json_nodes_iter, format_json_f64, json_coerce_bool, json_coerce_f64,
    json_coerce_i32, json_coerce_i64, json_coerce_string, json_object_to_value, refuse,
    uri_percent_decode,
};

impl Evaluator<'_, '_> {
    // =========================================================================
    // org.json.JSONObject & org.json.JSONArray (backed by dexrs_json)
    // =========================================================================

    pub(super) fn remaining_json_nodes(&self) -> usize {
        self.sandbox.as_ref().map_or(0, |sb| {
            MAX_ANDROID_JSON_NODES.saturating_sub(sb.android.json_nodes)
        })
    }

    pub(super) fn charge_json_nodes(&mut self, nodes: usize) -> EvalResult<()> {
        if nodes > self.remaining_json_nodes() {
            return Err(Refusal::new(
                Reason::Budget,
                "android JSON node limit exceeded",
            ));
        }
        self.charge(nodes as u64)?;
        if let Some(sb) = &mut self.sandbox {
            sb.android.json_nodes = sb.android.json_nodes.saturating_add(nodes);
        }
        Ok(())
    }

    pub(super) fn alloc_json_object_from(&mut self, jv: JsonValue) -> EvalResult<EvalValue> {
        let limit = self.remaining_json_nodes();
        let Some(nodes) = count_json_nodes(&jv, limit) else {
            return Err(Refusal::new(
                Reason::Budget,
                "android JSON node limit exceeded",
            ));
        };
        self.charge_json_nodes(nodes)?;
        let JsonValue::Object(entries) = jv else {
            return refuse(Reason::Unmodelled, "expected JSONObject");
        };
        let map: BTreeMap<String, JsonValue> = entries.into_iter().collect();
        self.alloc_android_obj("Lorg/json/JSONObject;", AndroidObj::JsonObject(map))
    }

    pub(super) fn alloc_json_array_from(&mut self, jv: JsonValue) -> EvalResult<EvalValue> {
        let limit = self.remaining_json_nodes();
        let Some(nodes) = count_json_nodes(&jv, limit) else {
            return Err(Refusal::new(
                Reason::Budget,
                "android JSON node limit exceeded",
            ));
        };
        self.charge_json_nodes(nodes)?;
        let items = match jv {
            JsonValue::Array(items) => items,
            JsonValue::Scalars(s) => s.items().to_vec(),
            _ => return refuse(Reason::Unmodelled, "expected JSONArray"),
        };
        self.alloc_android_obj("Lorg/json/JSONArray;", AndroidObj::JsonArray(items))
    }

    pub(super) fn handle_json_object_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "JSONObject.<init> receiver",
        ))?;
        let map = match desc {
            "()V" => {
                self.charge_json_nodes(1)?;
                BTreeMap::new()
            }
            "(Ljava/lang/String;)V" => {
                let arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "JSONObject.<init> arg"))?;
                let text = self.read_str_req(&arg, "JSONObject(null)")?;
                match JsonValue::parse(&text) {
                    Ok(val @ JsonValue::Object(_)) => {
                        let limit = self.remaining_json_nodes();
                        let Some(nodes) = count_json_nodes(&val, limit) else {
                            return Err(Refusal::new(
                                Reason::Budget,
                                "android JSON node limit exceeded",
                            ));
                        };
                        self.charge_json_nodes(nodes)?;
                        match val {
                            JsonValue::Object(entries) => entries.into_iter().collect(),
                            _ => BTreeMap::new(),
                        }
                    }
                    Ok(_) => {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONObject"),
                            "JSONException",
                        );
                    }
                    Err(e) => {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some(&e.to_string()),
                            "JSONException",
                        );
                    }
                }
            }
            _ => return refuse(Reason::Unmodelled, "JSONObject constructor"),
        };
        self.init_android_obj(&recv, "Lorg/json/JSONObject;", AndroidObj::JsonObject(map))?;
        Ok(None)
    }

    pub(super) fn handle_json_array_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "JSONArray.<init> receiver",
        ))?;
        let items = match desc {
            "()V" => {
                self.charge_json_nodes(1)?;
                Vec::new()
            }
            "(Ljava/lang/String;)V" => {
                let arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "JSONArray.<init> arg"))?;
                let text = self.read_str_req(&arg, "JSONArray(null)")?;
                match JsonValue::parse(&text) {
                    Ok(val @ (JsonValue::Array(_) | JsonValue::Scalars(_))) => {
                        let limit = self.remaining_json_nodes();
                        let Some(nodes) = count_json_nodes(&val, limit) else {
                            return Err(Refusal::new(
                                Reason::Budget,
                                "android JSON node limit exceeded",
                            ));
                        };
                        self.charge_json_nodes(nodes)?;
                        match val {
                            JsonValue::Array(v) => v,
                            JsonValue::Scalars(s) => s.items().to_vec(),
                            _ => Vec::new(),
                        }
                    }
                    Ok(_) => {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONArray"),
                            "JSONException",
                        );
                    }
                    Err(e) => {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some(&e.to_string()),
                            "JSONException",
                        );
                    }
                }
            }
            _ => return refuse(Reason::Unmodelled, "JSONArray constructor"),
        };
        self.init_android_obj(&recv, "Lorg/json/JSONArray;", AndroidObj::JsonArray(items))?;
        Ok(None)
    }

    pub(super) fn eval_to_json_value(&mut self, v: &EvalValue) -> EvalResult<JsonValue> {
        if v.is_null() {
            self.charge_json_nodes(1)?;
            return Ok(JsonValue::Null);
        }
        match v {
            EvalValue::Ref(id) => {
                enum AndroidJsonPlan {
                    JsonObject(usize),
                    JsonArray(usize),
                    JsonNull,
                    Str(String),
                    Unsupported,
                }
                let limit = self.remaining_json_nodes();
                let plan = self.android_obj_by_id(*id).map(|aobj| match aobj {
                    AndroidObj::JsonObject(map) => count_json_nodes_iter(map.values(), 1, limit)
                        .map(AndroidJsonPlan::JsonObject)
                        .ok_or_else(|| {
                            Refusal::new(Reason::Budget, "android JSON node limit exceeded")
                        }),
                    AndroidObj::JsonArray(items) => count_json_nodes_iter(items.iter(), 1, limit)
                        .map(AndroidJsonPlan::JsonArray)
                        .ok_or_else(|| {
                            Refusal::new(Reason::Budget, "android JSON node limit exceeded")
                        }),
                    AndroidObj::JsonNull => Ok(AndroidJsonPlan::JsonNull),
                    AndroidObj::Uri(s) | AndroidObj::File(s) => Ok(AndroidJsonPlan::Str(s.clone())),
                    AndroidObj::Signature(b) => Ok(AndroidJsonPlan::Str(bytes_to_lower_hex(b))),
                    _ => Ok(AndroidJsonPlan::Unsupported),
                });
                if let Some(plan) = plan {
                    return match plan? {
                        AndroidJsonPlan::JsonObject(nodes) => {
                            self.charge_json_nodes(nodes)?;
                            match self.android_obj_by_id(*id) {
                                Some(AndroidObj::JsonObject(map)) => Ok(json_object_to_value(map)),
                                _ => refuse(Reason::Unmodelled, "unsupported JSON object value"),
                            }
                        }
                        AndroidJsonPlan::JsonArray(nodes) => {
                            self.charge_json_nodes(nodes)?;
                            match self.android_obj_by_id(*id) {
                                Some(AndroidObj::JsonArray(items)) => {
                                    Ok(JsonValue::Array(items.clone()))
                                }
                                _ => refuse(Reason::Unmodelled, "unsupported JSON object value"),
                            }
                        }
                        AndroidJsonPlan::JsonNull => {
                            self.charge_json_nodes(1)?;
                            Ok(JsonValue::Null)
                        }
                        AndroidJsonPlan::Str(s) => {
                            self.charge_json_nodes(1)?;
                            self.charge(s.len() as u64)?;
                            Ok(JsonValue::str(&s))
                        }
                        AndroidJsonPlan::Unsupported => {
                            refuse(Reason::Unmodelled, "unsupported JSON object value")
                        }
                    };
                }
                let jv = match self.heap.get(*id) {
                    Some(Obj::Str(u)) => {
                        let units = u.to_vec();
                        self.charge(units.len() as u64)?;
                        JsonValue::String(units)
                    }
                    Some(Obj::Boxed(kind, bits)) => match kind {
                        BoxKind::Boolean => JsonValue::Bool(*bits != 0),
                        BoxKind::Byte => JsonValue::Number((*bits as i8).to_string()),
                        BoxKind::Short => JsonValue::Number((*bits as i16).to_string()),
                        BoxKind::Int => JsonValue::Number((*bits as i32).to_string()),
                        BoxKind::Long => JsonValue::Number(bits.to_string()),
                        BoxKind::Char => JsonValue::String(vec![*bits as u16]),
                        BoxKind::Float => {
                            let f = f32::from_bits(*bits as u32);
                            if f.is_nan() || f.is_infinite() {
                                return self.throw_runtime(
                                    "Lorg/json/JSONException;",
                                    Some("Forbidden numeric value"),
                                    "JSONException",
                                );
                            }
                            JsonValue::Number(format_json_f64(f64::from(f)))
                        }
                        BoxKind::Double => {
                            let d = f64::from_bits(*bits as u64);
                            if d.is_nan() || d.is_infinite() {
                                return self.throw_runtime(
                                    "Lorg/json/JSONException;",
                                    Some("Forbidden numeric value"),
                                    "JSONException",
                                );
                            }
                            JsonValue::Number(format_json_f64(d))
                        }
                    },
                    _ => return refuse(Reason::Unmodelled, "unsupported JSON value"),
                };
                self.charge_json_nodes(1)?;
                Ok(jv)
            }
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque JSON value"),
            _ => refuse(Reason::Unmodelled, "unsupported JSON value"),
        }
    }

    pub(super) fn json_value_to_eval(
        &mut self,
        jv: &JsonValue,
        null_as_sentinel: bool,
    ) -> EvalResult<EvalValue> {
        match jv {
            JsonValue::Null => {
                if null_as_sentinel {
                    self.alloc_android_obj("Lorg/json/JSONObject$1;", AndroidObj::JsonNull)
                } else {
                    Ok(EvalValue::Null)
                }
            }
            JsonValue::Bool(b) => Ok(EvalValue::Ref(
                self.heap
                    .alloc(Obj::Boxed(BoxKind::Boolean, i64::from(*b)))?,
            )),
            JsonValue::Number(n) => {
                if let Ok(i) = n.parse::<i32>() {
                    Ok(EvalValue::Ref(
                        self.heap.alloc(Obj::Boxed(BoxKind::Int, i64::from(i)))?,
                    ))
                } else if let Ok(l) = n.parse::<i64>() {
                    Ok(EvalValue::Ref(
                        self.heap.alloc(Obj::Boxed(BoxKind::Long, l))?,
                    ))
                } else if let Ok(d) = n.parse::<f64>() {
                    Ok(EvalValue::Ref(
                        self.heap
                            .alloc(Obj::Boxed(BoxKind::Double, d.to_bits() as i64))?,
                    ))
                } else {
                    self.alloc_str(n)
                }
            }
            JsonValue::String(units) => {
                self.charge(units.len() as u64)?;
                self.heap.string(units.clone())
            }
            JsonValue::Object(_) => self.alloc_json_object_from(jv.clone()),
            JsonValue::Array(_) | JsonValue::Scalars(_) => self.alloc_json_array_from(jv.clone()),
        }
    }

    pub(super) fn try_json_object_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = EvalValue::Ref(recv_id);
        match (name, desc) {
            ("put" | "putOpt", "(Ljava/lang/String;Ljava/lang/Object;)Lorg/json/JSONObject;") => {
                let is_opt = name == "putOpt";
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        if is_opt {
                            return Ok(Some(recv));
                        }
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Names must be non-null"),
                            "JSONException",
                        );
                    };
                    if val_arg.is_null() {
                        if !is_opt {
                            if let Some(AndroidObj::JsonObject(map)) = self
                                .sandbox
                                .as_mut()
                                .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                            {
                                map.remove(&key);
                            }
                        }
                        return Ok(Some(recv));
                    }
                    let jv = self.eval_to_json_value(&val_arg)?;
                    if let Some(AndroidObj::JsonObject(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.insert(key, jv);
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(Ljava/lang/String;I)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_json_key(&key_arg)?;
                    let EvalValue::I32(n) = val_arg else {
                        return refuse(Reason::Unmodelled, "JSONObject.put(int)");
                    };
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonObject(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.insert(key, JsonValue::int(i64::from(n)));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(Ljava/lang/String;J)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_json_key(&key_arg)?;
                    let EvalValue::I64(n) = val_arg else {
                        return refuse(Reason::Unmodelled, "JSONObject.put(long)");
                    };
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonObject(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.insert(key, JsonValue::int(n));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(Ljava/lang/String;D)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_json_key(&key_arg)?;
                    let EvalValue::I64(bits) = val_arg else {
                        return refuse(Reason::Unmodelled, "JSONObject.put(double)");
                    };
                    let d = f64::from_bits(bits as u64);
                    if d.is_nan() || d.is_infinite() {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Forbidden numeric value"),
                            "JSONException",
                        );
                    }
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonObject(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.insert(key, JsonValue::Number(format_json_f64(d)));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(Ljava/lang/String;Z)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_json_key(&key_arg)?;
                    let EvalValue::I32(b) = val_arg else {
                        return refuse(Reason::Unmodelled, "JSONObject.put(boolean)");
                    };
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonObject(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.insert(key, JsonValue::Bool(b != 0));
                    }
                    Ok(Some(recv))
                })())
            }
            ("has", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(EvalValue::boolean(false)));
                    };
                    let has = matches!(
                        self.android_obj_by_id(recv_id),
                        Some(AndroidObj::JsonObject(map)) if map.contains_key(&key)
                    );
                    Ok(Some(EvalValue::boolean(has)))
                })())
            }
            ("isNull", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(EvalValue::boolean(true)));
                    };
                    let is_null = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::JsonObject(map)) => {
                            map.get(&key).is_none_or(JsonValue::is_null)
                        }
                        _ => true,
                    };
                    Ok(Some(EvalValue::boolean(is_null)))
                })())
            }
            ("length", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::JsonObject(map)) => map.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("keys", "()Ljava/util/Iterator;") => Some((|| {
                self.charge(1)?;
                let keys: Vec<String> = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::JsonObject(map)) => map.keys().cloned().collect(),
                    _ => Vec::new(),
                };
                let mut items = Vec::with_capacity(keys.len());
                for k in keys {
                    items.push(self.alloc_str(&k)?);
                }
                let list = self.new_list(items)?;
                self.java_call(&list, "iterator", "()Ljava/util/Iterator;", &[])
            })()),
            ("remove", "(Ljava/lang/String;)Ljava/lang/Object;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let removed = match self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        Some(AndroidObj::JsonObject(map)) => map.remove(&key),
                        _ => None,
                    };
                    match removed {
                        Some(jv) => self.json_value_to_eval(&jv, true).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("names", "()Lorg/json/JSONArray;") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::JsonObject(map)) if !map.is_empty() => map.len(),
                    _ => return Ok(Some(EvalValue::Null)),
                };
                self.charge_json_nodes(len.saturating_add(1))?;
                let keys: Vec<JsonValue> = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::JsonObject(map)) => {
                        map.keys().map(|k| JsonValue::str(k)).collect()
                    }
                    _ => return Ok(Some(EvalValue::Null)),
                };
                self.alloc_android_obj("Lorg/json/JSONArray;", AndroidObj::JsonArray(keys))
                    .map(Some)
            })()),
            ("toString", "(I)Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let Some(AndroidObj::JsonObject(map)) = self.android_obj_by_id(recv_id).cloned()
                else {
                    return refuse(Reason::Unmodelled, "not a JSONObject");
                };
                let text = json_object_to_value(&map).to_pretty();
                self.alloc_str(text.trim_end_matches('\n')).map(Some)
            })()),
            ("get", "(Ljava/lang/String;)Ljava/lang/Object;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    self.json_value_to_eval(&jv, true).map(Some)
                })())
            }
            ("opt", "(Ljava/lang/String;)Ljava/lang/Object;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    match self.json_object_lookup(recv_id, &key_arg)? {
                        Some(jv) => self.json_value_to_eval(&jv, true).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("getString", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match json_coerce_string(&jv) {
                        Some(s) => self.alloc_str(&s).map(Some),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to String"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optString", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let s = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_string(&jv))
                        .unwrap_or_default();
                    self.alloc_str(&s).map(Some)
                })())
            }
            ("optString", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    match self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_string(&jv))
                    {
                        Some(s) => self.alloc_str(&s).map(Some),
                        None => Ok(Some(def_arg)),
                    }
                })())
            }
            ("getInt", "(Ljava/lang/String;)I") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match json_coerce_i32(&jv) {
                        Some(n) => Ok(Some(EvalValue::I32(n))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to int"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optInt", "(Ljava/lang/String;)I") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_i32(&jv))
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I32(n)))
                })())
            }
            ("optInt", "(Ljava/lang/String;I)I") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_i32(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(n)))
                })())
            }
            ("getLong", "(Ljava/lang/String;)J") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match json_coerce_i64(&jv) {
                        Some(n) => Ok(Some(EvalValue::I64(n))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to long"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optLong", "(Ljava/lang/String;)J") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_i64(&jv))
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I64(n)))
                })())
            }
            ("optLong", "(Ljava/lang/String;J)J") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_i64(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(n)))
                })())
            }
            ("getDouble", "(Ljava/lang/String;)D") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match json_coerce_f64(&jv) {
                        Some(d) => Ok(Some(EvalValue::double(d))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to double"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optDouble", "(Ljava/lang/String;)D") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let d = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_f64(&jv))
                        .unwrap_or(f64::NAN);
                    Ok(Some(EvalValue::double(d)))
                })())
            }
            ("optDouble", "(Ljava/lang/String;D)D") => {
                let key_arg = args.get(1)?.clone();
                let def_bits = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let val = match self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_f64(&jv))
                    {
                        Some(d) => EvalValue::double(d),
                        None => EvalValue::I64(def_bits),
                    };
                    Ok(Some(val))
                })())
            }
            ("getBoolean", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match json_coerce_bool(&jv) {
                        Some(b) => Ok(Some(EvalValue::boolean(b))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to boolean"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optBoolean", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let b = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_bool(&jv))
                        .unwrap_or(false);
                    Ok(Some(EvalValue::boolean(b)))
                })())
            }
            ("optBoolean", "(Ljava/lang/String;Z)Z") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().is_some_and(|x| x != 0);
                Some((|| {
                    self.charge(1)?;
                    let b = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_bool(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::boolean(b)))
                })())
            }
            ("getJSONObject", "(Ljava/lang/String;)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match jv {
                        JsonValue::Object(_) => self.alloc_json_object_from(jv).map(Some),
                        _ => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONObject"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optJSONObject", "(Ljava/lang/String;)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    match self.json_object_lookup(recv_id, &key_arg)? {
                        Some(jv @ JsonValue::Object(_)) => {
                            self.alloc_json_object_from(jv).map(Some)
                        }
                        _ => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("getJSONArray", "(Ljava/lang/String;)Lorg/json/JSONArray;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match jv {
                        JsonValue::Array(_) | JsonValue::Scalars(_) => {
                            self.alloc_json_array_from(jv).map(Some)
                        }
                        _ => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONArray"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optJSONArray", "(Ljava/lang/String;)Lorg/json/JSONArray;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    match self.json_object_lookup(recv_id, &key_arg)? {
                        Some(jv @ (JsonValue::Array(_) | JsonValue::Scalars(_))) => {
                            self.alloc_json_array_from(jv).map(Some)
                        }
                        _ => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            _ => None,
        }
    }

    pub(super) fn read_json_key(&mut self, key_arg: &EvalValue) -> EvalResult<String> {
        match self.read_str_opt(key_arg)? {
            Some(k) => Ok(k),
            None => self.throw_runtime(
                "Lorg/json/JSONException;",
                Some("Names must be non-null"),
                "JSONException",
            ),
        }
    }

    pub(super) fn json_object_lookup(
        &mut self,
        recv_id: ObjId,
        key_arg: &EvalValue,
    ) -> EvalResult<Option<JsonValue>> {
        let Some(key) = self.read_str_opt(key_arg)? else {
            return Ok(None);
        };
        Ok(match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::JsonObject(map)) => map.get(&key).cloned(),
            _ => None,
        })
    }

    pub(super) fn json_object_require(
        &mut self,
        recv_id: ObjId,
        key_arg: &EvalValue,
    ) -> EvalResult<JsonValue> {
        let key = self.read_json_key(key_arg)?;
        let val = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::JsonObject(map)) => map.get(&key).cloned(),
            _ => None,
        };
        match val {
            Some(jv) => Ok(jv),
            None => self.throw_runtime(
                "Lorg/json/JSONException;",
                Some(&format!("No value for {key}")),
                "JSONException",
            ),
        }
    }

    pub(super) fn try_json_array_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = EvalValue::Ref(recv_id);
        match (name, desc) {
            ("put", "(Ljava/lang/Object;)Lorg/json/JSONArray;") => {
                let val_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.eval_to_json_value(&val_arg)?;
                    if let Some(AndroidObj::JsonArray(items)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        items.push(jv);
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(I)Lorg/json/JSONArray;") => {
                let val = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonArray(items)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        items.push(JsonValue::int(i64::from(val)));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(J)Lorg/json/JSONArray;") => {
                let val = args.get(1)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonArray(items)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        items.push(JsonValue::int(val));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(D)Lorg/json/JSONArray;") => {
                let bits = args.get(1)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    let d = f64::from_bits(bits as u64);
                    if d.is_nan() || d.is_infinite() {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Forbidden numeric value"),
                            "JSONException",
                        );
                    }
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonArray(items)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        items.push(JsonValue::Number(format_json_f64(d)));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(Z)Lorg/json/JSONArray;") => {
                let b = args.get(1)?.as_i32()? != 0;
                Some((|| {
                    self.charge(1)?;
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonArray(items)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        items.push(JsonValue::Bool(b));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(ILjava/lang/Object;)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.eval_to_json_value(&val_arg)?;
                    self.json_array_set(recv_id, idx, jv)?;
                    Ok(Some(recv))
                })())
            }
            ("put", "(II)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                let val = args.get(2)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    self.json_array_set(recv_id, idx, JsonValue::int(i64::from(val)))?;
                    Ok(Some(recv))
                })())
            }
            ("put", "(IJ)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                let val = args.get(2)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    self.json_array_set(recv_id, idx, JsonValue::int(val))?;
                    Ok(Some(recv))
                })())
            }
            ("put", "(ID)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                let bits = args.get(2)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    let d = f64::from_bits(bits as u64);
                    if d.is_nan() || d.is_infinite() {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Forbidden numeric value"),
                            "JSONException",
                        );
                    }
                    self.json_array_set(recv_id, idx, JsonValue::Number(format_json_f64(d)))?;
                    Ok(Some(recv))
                })())
            }
            ("put", "(IZ)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                let b = args.get(2)?.as_i32()? != 0;
                Some((|| {
                    self.charge(1)?;
                    self.json_array_set(recv_id, idx, JsonValue::Bool(b))?;
                    Ok(Some(recv))
                })())
            }
            ("length", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::JsonArray(items)) => items.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("isNull", "(I)Z") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let is_null = self
                        .json_array_lookup(recv_id, idx)
                        .is_none_or(|jv| jv.is_null());
                    Ok(Some(EvalValue::boolean(is_null)))
                })())
            }
            ("remove", "(I)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let removed = if idx >= 0 {
                        let i = idx as usize;
                        match self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            Some(AndroidObj::JsonArray(items)) if i < items.len() => {
                                Some(items.remove(i))
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };
                    match removed {
                        Some(jv) => self.json_value_to_eval(&jv, true).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("toString", "(I)Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let Some(AndroidObj::JsonArray(items)) = self.android_obj_by_id(recv_id).cloned()
                else {
                    return refuse(Reason::Unmodelled, "not a JSONArray");
                };
                let text = JsonValue::Array(items).to_pretty();
                self.alloc_str(text.trim_end_matches('\n')).map(Some)
            })()),
            ("join", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let sep_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let sep = self.read_str_opt(&sep_arg)?.unwrap_or_default();
                    let Some(AndroidObj::JsonArray(items)) =
                        self.android_obj_by_id(recv_id).cloned()
                    else {
                        return refuse(Reason::Unmodelled, "not a JSONArray");
                    };
                    self.charge(items.len() as u64)?;
                    let mut out = String::new();
                    for (i, item) in items.iter().enumerate() {
                        if i > 0 {
                            out.push_str(&sep);
                        }
                        out.push_str(&item.to_json());
                    }
                    self.alloc_str(&out).map(Some)
                })())
            }
            ("get", "(I)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    self.json_value_to_eval(&jv, true).map(Some)
                })())
            }
            ("opt", "(I)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    match self.json_array_lookup(recv_id, idx) {
                        Some(jv) => self.json_value_to_eval(&jv, true).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("getString", "(I)Ljava/lang/String;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match json_coerce_string(&jv) {
                        Some(s) => self.alloc_str(&s).map(Some),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to String"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optString", "(I)Ljava/lang/String;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let s = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_string(&jv))
                        .unwrap_or_default();
                    self.alloc_str(&s).map(Some)
                })())
            }
            ("optString", "(ILjava/lang/String;)Ljava/lang/String;") => {
                let idx = args.get(1)?.as_i32()?;
                let def_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    match self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_string(&jv))
                    {
                        Some(s) => self.alloc_str(&s).map(Some),
                        None => Ok(Some(def_arg)),
                    }
                })())
            }
            ("getInt", "(I)I") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match json_coerce_i32(&jv) {
                        Some(n) => Ok(Some(EvalValue::I32(n))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to int"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optInt", "(I)I") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_i32(&jv))
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I32(n)))
                })())
            }
            ("optInt", "(II)I") => {
                let idx = args.get(1)?.as_i32()?;
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_i32(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(n)))
                })())
            }
            ("getLong", "(I)J") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match json_coerce_i64(&jv) {
                        Some(n) => Ok(Some(EvalValue::I64(n))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to long"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optLong", "(I)J") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_i64(&jv))
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I64(n)))
                })())
            }
            ("optLong", "(IJ)J") => {
                let idx = args.get(1)?.as_i32()?;
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_i64(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(n)))
                })())
            }
            ("getDouble", "(I)D") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match json_coerce_f64(&jv) {
                        Some(d) => Ok(Some(EvalValue::double(d))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to double"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optDouble", "(I)D") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let d = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_f64(&jv))
                        .unwrap_or(f64::NAN);
                    Ok(Some(EvalValue::double(d)))
                })())
            }
            ("optDouble", "(ID)D") => {
                let idx = args.get(1)?.as_i32()?;
                let def_bits = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let val = match self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_f64(&jv))
                    {
                        Some(d) => EvalValue::double(d),
                        None => EvalValue::I64(def_bits),
                    };
                    Ok(Some(val))
                })())
            }
            ("getBoolean", "(I)Z") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match json_coerce_bool(&jv) {
                        Some(b) => Ok(Some(EvalValue::boolean(b))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to boolean"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optBoolean", "(I)Z") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let b = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_bool(&jv))
                        .unwrap_or(false);
                    Ok(Some(EvalValue::boolean(b)))
                })())
            }
            ("optBoolean", "(IZ)Z") => {
                let idx = args.get(1)?.as_i32()?;
                let def = args.get(2)?.as_i32().is_some_and(|x| x != 0);
                Some((|| {
                    self.charge(1)?;
                    let b = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_bool(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::boolean(b)))
                })())
            }
            ("getJSONObject", "(I)Lorg/json/JSONObject;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match jv {
                        JsonValue::Object(_) => self.alloc_json_object_from(jv).map(Some),
                        _ => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONObject"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optJSONObject", "(I)Lorg/json/JSONObject;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    match self.json_array_lookup(recv_id, idx) {
                        Some(jv @ JsonValue::Object(_)) => {
                            self.alloc_json_object_from(jv).map(Some)
                        }
                        _ => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("getJSONArray", "(I)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match jv {
                        JsonValue::Array(_) | JsonValue::Scalars(_) => {
                            self.alloc_json_array_from(jv).map(Some)
                        }
                        _ => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONArray"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optJSONArray", "(I)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    match self.json_array_lookup(recv_id, idx) {
                        Some(jv @ (JsonValue::Array(_) | JsonValue::Scalars(_))) => {
                            self.alloc_json_array_from(jv).map(Some)
                        }
                        _ => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            _ => None,
        }
    }

    pub(super) fn json_array_set(
        &mut self,
        recv_id: ObjId,
        idx: i32,
        jv: JsonValue,
    ) -> EvalResult<()> {
        if idx < 0 {
            return self.throw_runtime(
                "Lorg/json/JSONException;",
                Some("JSONArray index negative"),
                "JSONException",
            );
        }
        let i = idx as usize;
        let current_len = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::JsonArray(items)) => items.len(),
            _ => return Ok(()),
        };
        let added = i
            .checked_add(1)
            .map_or(usize::MAX, |need| need.saturating_sub(current_len));
        if added > 0 {
            self.charge_json_nodes(added)?;
        }
        if let Some(AndroidObj::JsonArray(items)) = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
        {
            if i >= items.len() {
                items.resize(i + 1, JsonValue::Null);
            }
            if let Some(slot) = items.get_mut(i) {
                *slot = jv;
            }
        }
        Ok(())
    }

    pub(super) fn json_array_lookup(&self, recv_id: ObjId, idx: i32) -> Option<JsonValue> {
        if idx < 0 {
            return None;
        }
        match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::JsonArray(items)) => items.get(idx as usize).cloned(),
            _ => None,
        }
    }

    pub(super) fn json_array_require(&mut self, recv_id: ObjId, idx: i32) -> EvalResult<JsonValue> {
        match self.json_array_lookup(recv_id, idx) {
            Some(jv) => Ok(jv),
            None => self.throw_runtime(
                "Lorg/json/JSONException;",
                Some(&format!("Index {idx} out of range")),
                "JSONException",
            ),
        }
    }

    // =========================================================================
    // android.os.Bundle
    // =========================================================================

    pub(super) fn handle_bundle_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "Bundle.<init> receiver"))?;
        let map = match desc {
            "()V" | "(I)V" => BTreeMap::new(),
            "(Landroid/os/Bundle;)V" => match args.get(1).and_then(|v| self.android_obj(v)) {
                Some(AndroidObj::Bundle(m)) => m.clone(),
                _ => BTreeMap::new(),
            },
            _ => return refuse(Reason::Unmodelled, "Bundle constructor"),
        };
        self.init_android_obj(&recv, "Landroid/os/Bundle;", AndroidObj::Bundle(map))?;
        Ok(None)
    }

    pub(super) fn try_bundle_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            (
                "putString" | "putInt" | "putLong" | "putBoolean" | "putFloat" | "putDouble"
                | "putByteArray" | "putBundle",
                _,
            ) if desc.ends_with(")V") && args.len() == 3 => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        // As on a device, so that `get` gives an object of the right class.
                        let kind = match name {
                            "putInt" => Some(BoxKind::Int),
                            "putLong" => Some(BoxKind::Long),
                            "putBoolean" => Some(BoxKind::Boolean),
                            "putFloat" => Some(BoxKind::Float),
                            "putDouble" => Some(BoxKind::Double),
                            _ => None,
                        };
                        let bits = match val_arg {
                            EvalValue::I32(n) if name == "putFloat" => Some(i64::from(n as u32)),
                            EvalValue::I32(n) => Some(i64::from(n)),
                            EvalValue::I64(n) => Some(n),
                            _ => None,
                        };
                        let val_arg = match kind.zip(bits) {
                            Some((k, n)) => EvalValue::Ref(self.heap.alloc(Obj::Boxed(k, n))?),
                            None => val_arg,
                        };
                        if let Some(AndroidObj::Bundle(map)) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            map.insert(key, val_arg);
                        }
                    }
                    Ok(None)
                })())
            }
            ("putAll", "(Landroid/os/Bundle;)V") => {
                let other_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let other_entries = match self.android_obj(&other_arg) {
                        Some(AndroidObj::Bundle(m)) => m.clone(),
                        _ => return Ok(None),
                    };
                    if let Some(AndroidObj::Bundle(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.extend(other_entries);
                    }
                    Ok(None)
                })())
            }
            // `new Bundle(this)`: a copy of the map, with the same values.
            ("clone", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let map = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Bundle(map)) => map.clone(),
                    _ => BTreeMap::new(),
                };
                self.charge(map.len() as u64)?;
                self.alloc_android_obj("Landroid/os/Bundle;", AndroidObj::Bundle(map))
                    .map(Some)
            })()),
            ("getString", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    Ok(Some(
                        self.bundle_string(recv_id, &key_arg)?
                            .unwrap_or(EvalValue::Null),
                    ))
                })())
            }
            ("getString", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    Ok(Some(self.bundle_string(recv_id, &key_arg)?.unwrap_or(def)))
                })())
            }
            ("getInt", "(Ljava/lang/String;)I") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getInt", "(Ljava/lang/String;I)I") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getLong", "(Ljava/lang/String;)J") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            ("getLong", "(Ljava/lang/String;J)J") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            ("getBoolean", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .is_some_and(|x| x != 0);
                    Ok(Some(EvalValue::boolean(v)))
                })())
            }
            ("getBoolean", "(Ljava/lang/String;Z)Z") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().is_some_and(|x| x != 0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .map_or(def, |x| x != 0);
                    Ok(Some(EvalValue::boolean(v)))
                })())
            }
            ("getFloat", "(Ljava/lang/String;)F") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getFloat", "(Ljava/lang/String;F)F") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getDouble", "(Ljava/lang/String;)D") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            ("getDouble", "(Ljava/lang/String;D)D") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            (
                "getByteArray" | "getBundle" | "get",
                "(Ljava/lang/String;)[B"
                | "(Ljava/lang/String;)Landroid/os/Bundle;"
                | "(Ljava/lang/String;)Ljava/lang/Object;",
            ) => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    match self.bundle_object(recv_id, &key_arg)? {
                        // An intent's extra, whose type is not known any more.
                        Some(EvalValue::I32(_) | EvalValue::I64(_)) => {
                            refuse(Reason::Unmodelled, "Bundle.get of an Intent's number")
                        }
                        value => Ok(Some(value.unwrap_or(EvalValue::Null))),
                    }
                })())
            }
            ("containsKey", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let has = self.bundle_lookup(recv_id, &key_arg)?.is_some();
                    Ok(Some(EvalValue::boolean(has)))
                })())
            }
            ("remove", "(Ljava/lang/String;)V") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::Bundle(map)) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            map.remove(&key);
                        }
                    }
                    Ok(None)
                })())
            }
            ("clear", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::Bundle(map)) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    map.clear();
                }
                Ok(None)
            })()),
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Bundle(map)) => map.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("isEmpty", "()Z") => Some((|| {
                self.charge(1)?;
                let empty = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Bundle(map)) => map.is_empty(),
                    _ => true,
                };
                Ok(Some(EvalValue::boolean(empty)))
            })()),
            ("keySet", "()Ljava/util/Set;") => Some((|| {
                self.charge(1)?;
                let keys = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Bundle(map)) => map.keys().cloned().collect(),
                    _ => Vec::new(),
                };
                self.bundle_keys(keys).map(Some)
            })()),
            _ => None,
        }
    }

    /// The value of a key for `getInt` and the like, without its box.
    pub(super) fn bundle_lookup(
        &mut self,
        recv_id: ObjId,
        key_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        let value = self.bundle_object(recv_id, key_arg)?;
        Ok(value.map(|v| self.without_box(v)))
    }

    fn without_box(&self, value: EvalValue) -> EvalValue {
        match &value {
            EvalValue::Ref(id) => match self.heap.get(*id) {
                Some(Obj::Boxed(BoxKind::Long | BoxKind::Double, bits)) => EvalValue::I64(*bits),
                Some(Obj::Boxed(_, bits)) => EvalValue::I32(*bits as i32),
                _ => value,
            },
            _ => value,
        }
    }

    /// `getString`, which takes a value of another type for a missing one.
    fn bundle_string(
        &mut self,
        recv_id: ObjId,
        key_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        let value = self.bundle_object(recv_id, key_arg)?;
        Ok(value.filter(|v| matches!(self.heap.str_of(v), Ok(Some(_)))))
    }

    fn bundle_object(
        &mut self,
        recv_id: ObjId,
        key_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        let Some(key) = self.read_str_opt(key_arg)? else {
            return Ok(None);
        };
        Ok(match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::Bundle(map)) => map.get(&key).cloned(),
            _ => None,
        })
    }

    // =========================================================================
    // android.content.Intent
    // =========================================================================

    pub(super) fn handle_intent_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "Intent.<init> receiver"))?;
        let text = |ev: &mut Self, i: usize| match args.get(i) {
            Some(v) => ev.read_str_opt(v),
            None => Ok(None),
        };
        let uri = |ev: &Self, i: usize| match args.get(i).and_then(|v| ev.android_obj(v)) {
            Some(AndroidObj::Uri(s)) => Some(s.clone()),
            _ => None,
        };
        let (action, data, component) = match desc {
            "()V" => (None, None, None),
            "(Ljava/lang/String;)V" => (text(self, 1)?, None, None),
            "(Ljava/lang/String;Landroid/net/Uri;)V" => (text(self, 1)?, uri(self, 2), None),
            "(Landroid/content/Context;Ljava/lang/Class;)V" => {
                (None, None, Some(self.intent_target(args.get(2))?))
            }
            "(Ljava/lang/String;Landroid/net/Uri;Landroid/content/Context;Ljava/lang/Class;)V" => (
                text(self, 1)?,
                uri(self, 2),
                Some(self.intent_target(args.get(4))?),
            ),
            "(Landroid/content/Intent;)V" => {
                let Some(copy @ AndroidObj::Intent { .. }) =
                    args.get(1).and_then(|v| self.android_obj(v)).cloned()
                else {
                    return refuse(Reason::Unmodelled, "Intent copy of an unknown Intent");
                };
                self.init_android_obj(&recv, "Landroid/content/Intent;", copy)?;
                return Ok(None);
            }
            _ => return refuse(Reason::Unmodelled, "Intent constructor"),
        };
        let intent = AndroidObj::Intent {
            action,
            data,
            extras: BTreeMap::new(),
            flags: 0,
            package: None,
            component,
        };
        self.init_android_obj(&recv, "Landroid/content/Intent;", intent)?;
        Ok(None)
    }

    /// The component a `Class` of this app names, as `new ComponentName(context, cls)` does.
    pub(crate) fn intent_target(
        &mut self,
        class: Option<&EvalValue>,
    ) -> EvalResult<(String, String)> {
        match class {
            Some(EvalValue::Class(desc)) => Ok((
                self.effective_package_name(),
                super::descriptor_to_binary_name(desc).unwrap_or_else(|| desc.to_string()),
            )),
            Some(EvalValue::Null) => {
                self.throw_runtime("Ljava/lang/NullPointerException;", None, "null component")
            }
            _ => refuse(Reason::Unmodelled, "component of an unknown Class"),
        }
    }

    pub(super) fn try_intent_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = EvalValue::Ref(recv_id);
        match (name, desc) {
            ("setAction", "(Ljava/lang/String;)Landroid/content/Intent;") => {
                let act_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let act = self.read_str_opt(&act_arg)?;
                    if let Some(AndroidObj::Intent { action, .. }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        *action = act;
                    }
                    Ok(Some(recv))
                })())
            }
            ("getAction", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let act = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Intent { action, .. }) => action.clone(),
                    _ => None,
                };
                match act {
                    Some(s) => self.alloc_str(&s).map(Some),
                    None => Ok(Some(EvalValue::Null)),
                }
            })()),
            ("setData", "(Landroid/net/Uri;)Landroid/content/Intent;") => {
                let uri_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let new_data = match self.android_obj(&uri_arg) {
                        Some(AndroidObj::Uri(s)) => Some(s.clone()),
                        _ => None,
                    };
                    if let Some(AndroidObj::Intent { data, .. }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        *data = new_data;
                    }
                    Ok(Some(recv))
                })())
            }
            ("getData", "()Landroid/net/Uri;") => Some((|| {
                self.charge(1)?;
                let d = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Intent { data, .. }) => data.clone(),
                    _ => None,
                };
                match d {
                    Some(raw) => self
                        .alloc_android_obj("Landroid/net/Uri;", AndroidObj::Uri(raw))
                        .map(Some),
                    None => Ok(Some(EvalValue::Null)),
                }
            })()),
            ("getDataString", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let d = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Intent { data, .. }) => data.clone(),
                    _ => None,
                };
                match d {
                    Some(raw) => self.alloc_str(&raw).map(Some),
                    None => Ok(Some(EvalValue::Null)),
                }
            })()),
            ("putExtra", _) if desc.ends_with(")Landroid/content/Intent;") && args.len() == 3 => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::Intent { extras, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            extras.insert(key, val_arg);
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("putExtras", "(Landroid/os/Bundle;)Landroid/content/Intent;") => {
                let b_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries = match self.android_obj(&b_arg) {
                        Some(AndroidObj::Bundle(m)) => m.clone(),
                        _ => return Ok(Some(recv)),
                    };
                    if let Some(AndroidObj::Intent { extras, .. }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        extras.extend(entries);
                    }
                    Ok(Some(recv))
                })())
            }
            (
                "getStringExtra" | "getByteArrayExtra" | "getBundleExtra",
                "(Ljava/lang/String;)Ljava/lang/String;"
                | "(Ljava/lang/String;)[B"
                | "(Ljava/lang/String;)Landroid/os/Bundle;",
            ) => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    Ok(Some(
                        self.intent_extra_lookup(recv_id, &key_arg)?
                            .unwrap_or(EvalValue::Null),
                    ))
                })())
            }
            ("getIntExtra", "(Ljava/lang/String;I)I") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .intent_extra_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getLongExtra", "(Ljava/lang/String;J)J") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .intent_extra_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            ("getBooleanExtra", "(Ljava/lang/String;Z)Z") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().is_some_and(|x| x != 0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .intent_extra_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .map_or(def, |x| x != 0);
                    Ok(Some(EvalValue::boolean(v)))
                })())
            }
            ("getFloatExtra", "(Ljava/lang/String;F)F") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .intent_extra_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getDoubleExtra", "(Ljava/lang/String;D)D") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .intent_extra_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            ("getExtras", "()Landroid/os/Bundle;") => Some((|| {
                self.charge(1)?;
                let extras = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Intent { extras, .. }) if !extras.is_empty() => extras.clone(),
                    _ => return Ok(Some(EvalValue::Null)),
                };
                self.alloc_android_obj("Landroid/os/Bundle;", AndroidObj::Bundle(extras))
                    .map(Some)
            })()),
            ("hasExtra", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let has = self.intent_extra_lookup(recv_id, &key_arg)?.is_some();
                    Ok(Some(EvalValue::boolean(has)))
                })())
            }
            ("removeExtra", "(Ljava/lang/String;)V") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::Intent { extras, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            extras.remove(&key);
                        }
                    }
                    Ok(None)
                })())
            }
            _ => self.try_packer_intent_call(recv_id, name, desc, args),
        }
    }

    pub(super) fn intent_extra_lookup(
        &mut self,
        recv_id: ObjId,
        key_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        let Some(key) = self.read_str_opt(key_arg)? else {
            return Ok(None);
        };
        let value = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::Intent { extras, .. }) => extras.get(&key).cloned(),
            _ => None,
        };
        Ok(value.map(|v| self.without_box(v)))
    }

    // =========================================================================
    // android.net.Uri
    // =========================================================================

    pub(super) fn try_uri_call(
        &mut self,
        raw: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let parsed = ParsedUri::parse(raw);
        match (name, desc) {
            ("getScheme", "()Ljava/lang/String;") => Some(self.opt_str_result(parsed.scheme)),
            ("getAuthority", "()Ljava/lang/String;") => {
                Some(self.opt_str_result(parsed.authority.map(uri_percent_decode).as_deref()))
            }
            ("getHost", "()Ljava/lang/String;") => Some(self.opt_str_result(parsed.host)),
            ("getPort", "()I") => Some(self.charge(1).map(|()| Some(EvalValue::I32(parsed.port)))),
            ("getPath", "()Ljava/lang/String;") => {
                Some(self.opt_str_result(parsed.path.map(uri_percent_decode).as_deref()))
            }
            ("getLastPathSegment", "()Ljava/lang/String;") => {
                let seg = parsed.path.and_then(|p| {
                    let dec = uri_percent_decode(p);
                    dec.rsplit('/').find(|s| !s.is_empty()).map(str::to_owned)
                });
                Some(self.opt_str_result(seg.as_deref()))
            }
            ("getQuery", "()Ljava/lang/String;") => {
                Some(self.opt_str_result(parsed.query.map(uri_percent_decode).as_deref()))
            }
            ("getEncodedQuery", "()Ljava/lang/String;") => Some(self.opt_str_result(parsed.query)),
            ("getFragment", "()Ljava/lang/String;") => {
                Some(self.opt_str_result(parsed.fragment.map(uri_percent_decode).as_deref()))
            }
            ("getQueryParameter", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                let query_owned = parsed.query.map(str::to_owned);
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "Uri.getQueryParameter(null)")?;
                    let Some(q) = query_owned else {
                        return Ok(Some(EvalValue::Null));
                    };
                    for pair in q.split('&') {
                        if pair.is_empty() {
                            continue;
                        }
                        let (k_raw, v_raw) = pair.split_once('=').unwrap_or((pair, ""));
                        if uri_percent_decode(k_raw) == key {
                            let val = uri_percent_decode(v_raw);
                            return self.alloc_str(&val).map(Some);
                        }
                    }
                    Ok(Some(EvalValue::Null))
                })())
            }
            _ => None,
        }
    }

    pub(super) fn opt_str_result(&mut self, s: Option<&str>) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        match s {
            Some(text) => self.alloc_str(text).map(Some),
            None => Ok(Some(EvalValue::Null)),
        }
    }
}
