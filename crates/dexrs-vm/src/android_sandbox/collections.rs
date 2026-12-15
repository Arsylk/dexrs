//! Pure-Rust sandbox collections (`ArrayList`, `LinkedList`, `HashMap`, `HashSet`, `Collections`,
//! `Arrays`).

use super::{
    AndroidObj, ArrData, EvalEventKind, EvalResult, EvalValue, Evaluator, MAX_CAPTURED_EVENTS, Obj,
    ObjId, Reason, refuse,
};

impl Evaluator<'_, '_> {
    pub(super) fn try_sandbox_arrays_sort_objects(
        &mut self,
        arr_arg: &EvalValue,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if arr_arg.is_null() {
            return Some(self.charge(1).and_then(|()| {
                self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    Some("Arrays.sort(null)"),
                    "Arrays.sort(null)",
                )
            }));
        }
        let EvalValue::Ref(id) = arr_arg else {
            return None;
        };
        let items: Vec<EvalValue> = match self.heap.get(*id) {
            Some(Obj::Array(a)) => match &a.data {
                ArrData::L(v) => v.clone(),
                _ => return None,
            },
            _ => return None,
        };
        if items.len() <= 1 {
            return Some(self.charge(1).map(|()| None));
        }
        // Support sorting File[] / String[] by canonical key.
        let mut keyed: Vec<(String, EvalValue)> = Vec::with_capacity(items.len());
        for item in &items {
            if let EvalValue::Ref(eid) = item {
                if let Some(AndroidObj::File(p)) = self.android_obj_by_id(*eid) {
                    keyed.push((self.resolve_vfs_path(p), item.clone()));
                    continue;
                }
                if let Some(Obj::Str(u)) = self.heap.get(*eid) {
                    keyed.push((String::from_utf16_lossy(u), item.clone()));
                    continue;
                }
            }
            return None;
        }
        Some((|| {
            self.charge(keyed.len() as u64)?;
            keyed.sort_by(|a, b| a.0.cmp(&b.0));
            let sorted: Vec<EvalValue> = keyed.into_iter().map(|(_, v)| v).collect();
            let arr = self.heap.array_mut(arr_arg)?;
            if let ArrData::L(dst) = &mut arr.data {
                *dst = sorted;
            }
            Ok(None)
        })())
    }

    pub(super) fn handle_array_list_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "ArrayList.<init> receiver");
        };
        let mut items = Vec::new();
        match desc {
            "()V" => {}
            "(I)V" => {
                if let Some(EvalValue::I32(cap)) = args.get(1) {
                    if *cap < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Illegal Capacity"),
                            "ArrayList negative capacity",
                        );
                    }
                }
            }
            "(Ljava/util/Collection;)V" => {
                let Some(coll) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "ArrayList(Collection) arg");
                };
                if coll.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null Collection"),
                        "ArrayList(null)",
                    );
                }
                if let EvalValue::Ref(cid) = coll {
                    match self.android_obj_by_id(*cid).cloned() {
                        Some(AndroidObj::ArrayList(src) | AndroidObj::HashSet { items: src }) => {
                            self.charge(src.len() as u64)?;
                            items = src;
                        }
                        _ => {
                            return refuse(Reason::Unmodelled, "ArrayList(Collection) unsupported");
                        }
                    }
                } else {
                    return refuse(Reason::Unmodelled, "ArrayList(Collection) unsupported");
                }
            }
            _ => return refuse(Reason::Unmodelled, "ArrayList constructor"),
        }
        self.init_android_obj(&recv, "Ljava/util/ArrayList;", AndroidObj::ArrayList(items))?;
        Ok(None)
    }

    pub(super) fn handle_linked_list_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "LinkedList.<init> receiver");
        };
        let mut items = Vec::new();
        match desc {
            "()V" => {}
            "(Ljava/util/Collection;)V" => {
                let Some(coll) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "LinkedList(Collection) arg");
                };
                if coll.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null Collection"),
                        "LinkedList(null)",
                    );
                }
                if let EvalValue::Ref(cid) = coll {
                    match self.android_obj_by_id(*cid).cloned() {
                        Some(AndroidObj::ArrayList(src) | AndroidObj::HashSet { items: src }) => {
                            self.charge(src.len() as u64)?;
                            items = src;
                        }
                        _ => {
                            return refuse(
                                Reason::Unmodelled,
                                "LinkedList(Collection) unsupported",
                            );
                        }
                    }
                } else {
                    return refuse(Reason::Unmodelled, "LinkedList(Collection) unsupported");
                }
            }
            _ => return refuse(Reason::Unmodelled, "LinkedList constructor"),
        }
        self.init_android_obj(
            &recv,
            "Ljava/util/LinkedList;",
            AndroidObj::ArrayList(items),
        )?;
        Ok(None)
    }

    pub(super) fn try_array_list_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        const MAX_LIST_ITEMS: usize = 65_536;
        match (name, desc) {
            ("add", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        if items.len() >= MAX_LIST_ITEMS {
                            return refuse(Reason::Budget, "ArrayList item limit exceeded");
                        }
                        items.push(val);
                    }
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("add", "(ILjava/lang/Object;)V") => {
                let idx = args.get(1)?.as_i32()?;
                let val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.len(),
                        _ => return refuse(Reason::Unmodelled, "not an ArrayList"),
                    };
                    if idx < 0 || (idx as usize) > len {
                        return self.throw_runtime(
                            "Ljava/lang/IndexOutOfBoundsException;",
                            Some("ArrayList index out of bounds"),
                            "ArrayList.add index",
                        );
                    }
                    if len >= MAX_LIST_ITEMS {
                        return refuse(Reason::Budget, "ArrayList item limit exceeded");
                    }
                    let shift = len.saturating_sub(idx as usize);
                    self.charge(shift as u64)?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        items.insert(idx as usize, val);
                    }
                    Ok(None)
                })())
            }
            ("get", "(I)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let got = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) if idx >= 0 => {
                            items.get(idx as usize).cloned()
                        }
                        _ => None,
                    };
                    match got {
                        Some(v) => Ok(Some(v)),
                        None => self.throw_runtime(
                            "Ljava/lang/IndexOutOfBoundsException;",
                            Some("ArrayList index out of bounds"),
                            "ArrayList.get index",
                        ),
                    }
                })())
            }
            ("set", "(ILjava/lang/Object;)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                let val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not an ArrayList");
                    };
                    let Some(slot) = (idx >= 0).then(|| items.get_mut(idx as usize)).flatten()
                    else {
                        return self.throw_runtime(
                            "Ljava/lang/IndexOutOfBoundsException;",
                            Some("ArrayList index out of bounds"),
                            "ArrayList.set index",
                        );
                    };
                    let old = std::mem::replace(slot, val);
                    Ok(Some(old))
                })())
            }
            ("remove", "(I)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.len(),
                        _ => return refuse(Reason::Unmodelled, "not an ArrayList"),
                    };
                    if idx < 0 || (idx as usize) >= len {
                        return self.throw_runtime(
                            "Ljava/lang/IndexOutOfBoundsException;",
                            Some("ArrayList index out of bounds"),
                            "ArrayList.remove index",
                        );
                    }
                    let shift = len.saturating_sub((idx as usize).saturating_add(1));
                    self.charge(shift as u64)?;
                    let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not an ArrayList");
                    };
                    let old = items.remove(idx as usize);
                    Ok(Some(old))
                })())
            }
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("isEmpty", "()Z") => Some((|| {
                self.charge(1)?;
                let empty = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.is_empty(),
                    _ => true,
                };
                Ok(Some(EvalValue::boolean(empty)))
            })()),
            ("clear", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id) {
                    items.clear();
                }
                Ok(None)
            })()),
            ("toArray", "()[Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let items = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.clone(),
                    _ => Vec::new(),
                };
                self.charge(items.len() as u64)?;
                self.heap
                    .array("[Ljava/lang/Object;", ArrData::L(items))
                    .map(Some)
            })()),
            ("toArray", "([Ljava/lang/Object;)[Ljava/lang/Object;") => {
                let dst_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if dst_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("toArray(null)"),
                            "ArrayList.toArray(null)",
                        );
                    }
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(items.len() as u64)?;
                    let EvalValue::Ref(dst_id) = dst_arg else {
                        return refuse(Reason::Unmodelled, "ArrayList.toArray target");
                    };
                    let (dst_ty, dst_len) = match self.heap.get(dst_id) {
                        Some(Obj::Array(a)) => (a.ty.clone(), a.data.len()),
                        _ => return refuse(Reason::Unmodelled, "ArrayList.toArray non-array"),
                    };
                    if dst_len >= items.len() {
                        let arr = self.heap.array_mut(&dst_arg)?;
                        if let ArrData::L(dst) = &mut arr.data {
                            for (slot, v) in dst.iter_mut().zip(items.iter()) {
                                *slot = v.clone();
                            }
                            if let Some(term) = dst.get_mut(items.len()) {
                                *term = EvalValue::Null;
                            }
                        }
                        Ok(Some(dst_arg))
                    } else {
                        self.heap.array(&dst_ty, ArrData::L(items)).map(Some)
                    }
                })())
            }
            ("iterator", "()Ljava/util/Iterator;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj(
                    "Ljava/util/Iterator;",
                    AndroidObj::ListIter {
                        list_id: recv_id,
                        idx: 0,
                    },
                )
                .map(Some)
            })),
            ("contains", "(Ljava/lang/Object;)Z") => {
                let needle = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(items.len() as u64)?;
                    let found = items.iter().any(|x| self.sandbox_value_eq(x, &needle));
                    Ok(Some(EvalValue::boolean(found)))
                })())
            }
            ("indexOf", "(Ljava/lang/Object;)I") => {
                let needle = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(items.len() as u64)?;
                    let pos = items
                        .iter()
                        .position(|x| self.sandbox_value_eq(x, &needle))
                        .map_or(-1, |i| i as i32);
                    Ok(Some(EvalValue::I32(pos)))
                })())
            }
            ("lastIndexOf", "(Ljava/lang/Object;)I") => {
                let needle = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(items.len() as u64)?;
                    let pos = items
                        .iter()
                        .rposition(|x| self.sandbox_value_eq(x, &needle))
                        .map_or(-1, |i| i as i32);
                    Ok(Some(EvalValue::I32(pos)))
                })())
            }
            ("remove", "(Ljava/lang/Object;)Z") => {
                let needle = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.clone(),
                        _ => return Ok(Some(EvalValue::boolean(false))),
                    };
                    self.charge(items.len() as u64)?;
                    let pos = items.iter().position(|x| self.sandbox_value_eq(x, &needle));
                    if let Some(idx) = pos {
                        if let Some(AndroidObj::ArrayList(list)) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            list.remove(idx);
                        }
                        Ok(Some(EvalValue::boolean(true)))
                    } else {
                        Ok(Some(EvalValue::boolean(false)))
                    }
                })())
            }
            ("addAll", "(Ljava/util/Collection;)Z") => {
                let coll = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if coll.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("addAll(null)"),
                            "List.addAll(null)",
                        );
                    }
                    let extra = self.read_sandbox_collection_items(&coll)?;
                    self.charge(extra.len() as u64)?;
                    if extra.is_empty() {
                        return Ok(Some(EvalValue::boolean(false)));
                    }
                    let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not an ArrayList");
                    };
                    if items.len().saturating_add(extra.len()) > MAX_LIST_ITEMS {
                        return refuse(Reason::Budget, "ArrayList item limit exceeded");
                    }
                    items.extend(extra);
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            // LinkedList / Deque / Queue operations
            ("addFirst" | "push", "(Ljava/lang/Object;)V") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.len(),
                        _ => 0,
                    };
                    self.charge(1u64.saturating_add(len as u64))?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        if items.len() >= MAX_LIST_ITEMS {
                            return refuse(Reason::Budget, "LinkedList item limit exceeded");
                        }
                        items.insert(0, val);
                    }
                    Ok(None)
                })())
            }
            ("addLast", "(Ljava/lang/Object;)V") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        if items.len() >= MAX_LIST_ITEMS {
                            return refuse(Reason::Budget, "LinkedList item limit exceeded");
                        }
                        items.push(val);
                    }
                    Ok(None)
                })())
            }
            ("offer" | "offerLast", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        if items.len() >= MAX_LIST_ITEMS {
                            return refuse(Reason::Budget, "LinkedList item limit exceeded");
                        }
                        items.push(val);
                    }
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("offerFirst", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.len(),
                        _ => 0,
                    };
                    self.charge(1u64.saturating_add(len as u64))?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        if items.len() >= MAX_LIST_ITEMS {
                            return refuse(Reason::Budget, "LinkedList item limit exceeded");
                        }
                        items.insert(0, val);
                    }
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("removeFirst" | "pop" | "remove", "()Ljava/lang/Object;") => Some((|| {
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.len(),
                    _ => 0,
                };
                self.charge(1u64.saturating_add(len as u64))?;
                let removed = match self.android_obj_by_id_mut(recv_id) {
                    Some(AndroidObj::ArrayList(items)) if !items.is_empty() => {
                        Some(items.remove(0))
                    }
                    _ => None,
                };
                match removed {
                    Some(v) => Ok(Some(v)),
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("LinkedList is empty"),
                        "LinkedList.removeFirst empty",
                    ),
                }
            })()),
            ("removeLast", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let removed = match self.android_obj_by_id_mut(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.pop(),
                    _ => None,
                };
                match removed {
                    Some(v) => Ok(Some(v)),
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("LinkedList is empty"),
                        "LinkedList.removeLast empty",
                    ),
                }
            })()),
            ("getFirst" | "element", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let first = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.first().cloned(),
                    _ => None,
                };
                match first {
                    Some(v) => Ok(Some(v)),
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("LinkedList is empty"),
                        "LinkedList.getFirst empty",
                    ),
                }
            })()),
            ("getLast", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let last = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.last().cloned(),
                    _ => None,
                };
                match last {
                    Some(v) => Ok(Some(v)),
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("LinkedList is empty"),
                        "LinkedList.getLast empty",
                    ),
                }
            })()),
            ("peek" | "peekFirst", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let first = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.first().cloned(),
                    _ => None,
                };
                Ok(Some(first.unwrap_or(EvalValue::Null)))
            })()),
            ("peekLast", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let last = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.last().cloned(),
                    _ => None,
                };
                Ok(Some(last.unwrap_or(EvalValue::Null)))
            })()),
            ("poll" | "pollFirst", "()Ljava/lang/Object;") => Some((|| {
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.len(),
                    _ => 0,
                };
                self.charge(1u64.saturating_add(len as u64))?;
                let first = match self.android_obj_by_id_mut(recv_id) {
                    Some(AndroidObj::ArrayList(items)) if !items.is_empty() => {
                        Some(items.remove(0))
                    }
                    _ => None,
                };
                Ok(Some(first.unwrap_or(EvalValue::Null)))
            })()),
            ("pollLast", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let last = match self.android_obj_by_id_mut(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.pop(),
                    _ => None,
                };
                Ok(Some(last.unwrap_or(EvalValue::Null)))
            })()),
            _ => None,
        }
    }

    pub(super) fn try_list_iter_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let Some(AndroidObj::ListIter { list_id, idx }) = self.android_obj_by_id(recv_id).cloned()
        else {
            return None;
        };
        match (name, desc) {
            ("hasNext", "()Z") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(list_id) {
                    Some(AndroidObj::ArrayList(items)) => items.len(),
                    _ => 0,
                };
                Ok(Some(EvalValue::boolean(idx < len)))
            })()),
            ("next", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let item = match self.android_obj_by_id(list_id) {
                    Some(AndroidObj::ArrayList(items)) => items.get(idx).cloned(),
                    _ => None,
                };
                match item {
                    Some(v) => {
                        if let Some(AndroidObj::ListIter { idx: cur, .. }) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            *cur = idx + 1;
                        }
                        Ok(Some(v))
                    }
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("iterator exhausted"),
                        "Iterator.next",
                    ),
                }
            })()),
            _ => None,
        }
    }

    // -----------------------------------------------------------------------
    // Pure-Rust Sandbox Collections (HashMap, LinkedHashMap, HashSet,
    // LinkedHashSet, Map$Entry, CollectionIter, Collections.*, Arrays.asList)
    // -----------------------------------------------------------------------

    pub(crate) fn sandbox_value_eq(&self, a: &EvalValue, b: &EvalValue) -> bool {
        match (a, b) {
            (EvalValue::Null, EvalValue::Null) => true,
            (EvalValue::I32(x), EvalValue::I32(y)) => x == y,
            (EvalValue::I64(x), EvalValue::I64(y)) => x == y,
            (EvalValue::Class(x), EvalValue::Class(y)) => x == y,
            (EvalValue::Ref(id1), EvalValue::Ref(id2)) => {
                if id1 == id2 {
                    return true;
                }
                match (self.heap.get(*id1), self.heap.get(*id2)) {
                    (Some(Obj::Str(u1)), Some(Obj::Str(u2))) => u1 == u2,
                    (Some(Obj::Boxed(k1, b1)), Some(Obj::Boxed(k2, b2))) => k1 == k2 && b1 == b2,
                    (Some(Obj::Locale(l1)), Some(Obj::Locale(l2))) => l1 == l2,
                    (Some(Obj::Charset(c1)), Some(Obj::Charset(c2))) => c1 == c2,
                    (Some(Obj::Scratch(_)), Some(Obj::Scratch(_))) => {
                        match (self.android_obj_by_id(*id1), self.android_obj_by_id(*id2)) {
                            (Some(AndroidObj::File(x)), Some(AndroidObj::File(y)))
                            | (Some(AndroidObj::Path(x)), Some(AndroidObj::Path(y)))
                            | (Some(AndroidObj::Uri(x)), Some(AndroidObj::Uri(y)))
                            | (Some(AndroidObj::Url(x)), Some(AndroidObj::Url(y)))
                            | (
                                Some(AndroidObj::InetAddr { ip: x, .. }),
                                Some(AndroidObj::InetAddr { ip: y, .. }),
                            ) => x == y,
                            (Some(AndroidObj::Signature(x)), Some(AndroidObj::Signature(y))) => {
                                x == y
                            }
                            (Some(AndroidObj::JsonNull), Some(AndroidObj::JsonNull)) => true,
                            (Some(AndroidObj::Packer(x)), Some(AndroidObj::Packer(y))) => {
                                self.packer_object_equals(x, y).unwrap_or(false)
                            }
                            _ => false,
                        }
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    pub(crate) fn read_sandbox_collection_items(
        &self,
        coll: &EvalValue,
    ) -> EvalResult<Vec<EvalValue>> {
        let EvalValue::Ref(cid) = coll else {
            return refuse(Reason::Unmodelled, "unsupported Collection argument");
        };
        match self.android_obj_by_id(*cid) {
            Some(AndroidObj::ArrayList(items) | AndroidObj::HashSet { items }) => Ok(items.clone()),
            _ => refuse(Reason::Unmodelled, "unsupported Collection argument"),
        }
    }

    pub(super) fn handle_arrays_as_list(
        &mut self,
        arr_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        const MAX_COLLECTION_ITEMS: usize = 65_536;
        self.charge(1)?;
        if arr_arg.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("Arrays.asList(null)"),
                "Arrays.asList(null)",
            );
        }
        let items = {
            let Some(arr) = self.heap.array_of(arr_arg)? else {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    Some("Arrays.asList(null)"),
                    "Arrays.asList(null)",
                );
            };
            let ArrData::L(elems) = &arr.data else {
                return refuse(Reason::Unmodelled, "Arrays.asList non-object array");
            };
            if elems.len() > MAX_COLLECTION_ITEMS {
                return refuse(Reason::Budget, "Arrays.asList item limit exceeded");
            }
            elems.clone()
        };
        self.charge(items.len() as u64)?;
        self.alloc_android_obj("Ljava/util/ArrayList;", AndroidObj::ArrayList(items))
            .map(Some)
    }

    pub(super) fn try_collections_static_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("emptyList", "()Ljava/util/List;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj("Ljava/util/ArrayList;", AndroidObj::ArrayList(Vec::new()))
                    .map(Some)
            })),
            ("emptyMap", "()Ljava/util/Map;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj(
                    "Ljava/util/HashMap;",
                    AndroidObj::HashMap {
                        entries: Vec::new(),
                    },
                )
                .map(Some)
            })),
            ("emptySet", "()Ljava/util/Set;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj(
                    "Ljava/util/HashSet;",
                    AndroidObj::HashSet { items: Vec::new() },
                )
                .map(Some)
            })),
            ("singletonList", "(Ljava/lang/Object;)Ljava/util/List;") => {
                let item = args.first()?.clone();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ljava/util/ArrayList;",
                        AndroidObj::ArrayList(vec![item]),
                    )
                    .map(Some)
                }))
            }
            ("singleton", "(Ljava/lang/Object;)Ljava/util/Set;") => {
                let item = args.first()?.clone();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ljava/util/HashSet;",
                        AndroidObj::HashSet { items: vec![item] },
                    )
                    .map(Some)
                }))
            }
            ("singletonMap", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Map;") => {
                let k = args.first()?.clone();
                let v = args.get(1)?.clone();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ljava/util/HashMap;",
                        AndroidObj::HashMap {
                            entries: vec![(k, v)],
                        },
                    )
                    .map(Some)
                }))
            }
            ("unmodifiableList" | "synchronizedList", "(Ljava/util/List;)Ljava/util/List;")
            | ("unmodifiableMap" | "synchronizedMap", "(Ljava/util/Map;)Ljava/util/Map;")
            | ("unmodifiableSet" | "synchronizedSet", "(Ljava/util/Set;)Ljava/util/Set;") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    if arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("null collection"),
                            "Collections wrapper(null)",
                        );
                    }
                    Ok(Some(arg))
                })())
            }
            _ => None,
        }
    }

    pub(super) fn handle_hash_map_init(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        const MAX_MAP_ENTRIES: usize = 65_536;
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "HashMap.<init> receiver");
        };
        let mut entries = Vec::new();
        match desc {
            "()V" => {}
            "(I)V" | "(IF)V" | "(IFZ)V" => {
                if let Some(EvalValue::I32(cap)) = args.get(1) {
                    if *cap < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Illegal initial capacity"),
                            "HashMap negative capacity",
                        );
                    }
                }
            }
            "(Ljava/util/Map;)V" => {
                let Some(src) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "HashMap(Map) arg");
                };
                if src.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null Map"),
                        "HashMap(null)",
                    );
                }
                if let EvalValue::Ref(mid) = src {
                    if let Some(AndroidObj::HashMap {
                        entries: src_entries,
                    }) = self.android_obj_by_id(*mid).cloned()
                    {
                        if src_entries.len() > MAX_MAP_ENTRIES {
                            return refuse(Reason::Budget, "HashMap entry limit exceeded");
                        }
                        self.charge(src_entries.len() as u64)?;
                        entries = src_entries;
                    } else {
                        return refuse(Reason::Unmodelled, "HashMap(Map) unsupported");
                    }
                } else {
                    return refuse(Reason::Unmodelled, "HashMap(Map) unsupported");
                }
            }
            _ => return refuse(Reason::Unmodelled, "HashMap constructor"),
        }
        self.init_android_obj(&recv, class, AndroidObj::HashMap { entries })?;
        Ok(None)
    }

    pub(super) fn try_hash_map_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        const MAX_MAP_ENTRIES: usize = 65_536;
        match (name, desc) {
            ("put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;") => {
                let key = args.get(1)?.clone();
                let val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries_snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a HashMap"),
                    };
                    self.charge(entries_snapshot.len() as u64)?;
                    let existing_idx = entries_snapshot
                        .iter()
                        .position(|(k, _)| self.sandbox_value_eq(k, &key));
                    if let Some(idx) = existing_idx {
                        let Some(AndroidObj::HashMap { entries }) =
                            self.android_obj_by_id_mut(recv_id)
                        else {
                            return refuse(Reason::Unmodelled, "not a HashMap");
                        };
                        let old = entries
                            .get_mut(idx)
                            .map_or(EvalValue::Null, |slot| std::mem::replace(&mut slot.1, val));
                        Ok(Some(old))
                    } else {
                        let Some(AndroidObj::HashMap { entries }) =
                            self.android_obj_by_id_mut(recv_id)
                        else {
                            return refuse(Reason::Unmodelled, "not a HashMap");
                        };
                        if entries.len() >= MAX_MAP_ENTRIES {
                            return refuse(Reason::Budget, "HashMap entry limit exceeded");
                        }
                        entries.push((key, val));
                        Ok(Some(EvalValue::Null))
                    }
                })())
            }
            ("putIfAbsent", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;") => {
                let key = args.get(1)?.clone();
                let val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries_snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a HashMap"),
                    };
                    self.charge(entries_snapshot.len() as u64)?;
                    if let Some(idx) = entries_snapshot
                        .iter()
                        .position(|(k, _)| self.sandbox_value_eq(k, &key))
                    {
                        let cur = entries_snapshot
                            .get(idx)
                            .map_or(EvalValue::Null, |(_, v)| v.clone());
                        if !cur.is_null() {
                            return Ok(Some(cur));
                        }
                        if let Some(AndroidObj::HashMap { entries }) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            if let Some(slot) = entries.get_mut(idx) {
                                slot.1 = val;
                            }
                        }
                        return Ok(Some(EvalValue::Null));
                    }
                    let Some(AndroidObj::HashMap { entries }) = self.android_obj_by_id_mut(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not a HashMap");
                    };
                    if entries.len() >= MAX_MAP_ENTRIES {
                        return refuse(Reason::Budget, "HashMap entry limit exceeded");
                    }
                    entries.push((key, val));
                    Ok(Some(EvalValue::Null))
                })())
            }
            ("putAll", "(Ljava/util/Map;)V") => {
                let src = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if src.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("putAll(null)"),
                            "HashMap.putAll(null)",
                        );
                    }
                    let EvalValue::Ref(src_id) = src else {
                        return refuse(Reason::Unmodelled, "HashMap.putAll unsupported");
                    };
                    let Some(AndroidObj::HashMap {
                        entries: src_entries,
                    }) = self.android_obj_by_id(src_id).cloned()
                    else {
                        return refuse(Reason::Unmodelled, "HashMap.putAll unsupported");
                    };
                    for (k, v) in src_entries {
                        let cur_entries = match self.android_obj_by_id(recv_id) {
                            Some(AndroidObj::HashMap { entries }) => entries.clone(),
                            _ => return refuse(Reason::Unmodelled, "not a HashMap"),
                        };
                        self.charge(1u64.saturating_add(cur_entries.len() as u64))?;
                        let pos = cur_entries
                            .iter()
                            .position(|(ek, _)| self.sandbox_value_eq(ek, &k));
                        let Some(AndroidObj::HashMap { entries }) =
                            self.android_obj_by_id_mut(recv_id)
                        else {
                            return refuse(Reason::Unmodelled, "not a HashMap");
                        };
                        if let Some(idx) = pos {
                            if let Some(slot) = entries.get_mut(idx) {
                                slot.1 = v;
                            }
                        } else {
                            if entries.len() >= MAX_MAP_ENTRIES {
                                return refuse(Reason::Budget, "HashMap entry limit exceeded");
                            }
                            entries.push((k, v));
                        }
                    }
                    Ok(None)
                })())
            }
            ("get", "(Ljava/lang/Object;)Ljava/lang/Object;") => {
                let key = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries.len() as u64)?;
                    let val = entries
                        .iter()
                        .find(|(k, _)| self.sandbox_value_eq(k, &key))
                        .map_or(EvalValue::Null, |(_, v)| v.clone());
                    Ok(Some(val))
                })())
            }
            ("getOrDefault", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;") => {
                let key = args.get(1)?.clone();
                let default_val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries.len() as u64)?;
                    let val = entries
                        .iter()
                        .find(|(k, _)| self.sandbox_value_eq(k, &key))
                        .map_or(default_val, |(_, v)| v.clone());
                    Ok(Some(val))
                })())
            }
            ("containsKey", "(Ljava/lang/Object;)Z") => {
                let key = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries.len() as u64)?;
                    let found = entries.iter().any(|(k, _)| self.sandbox_value_eq(k, &key));
                    Ok(Some(EvalValue::boolean(found)))
                })())
            }
            ("containsValue", "(Ljava/lang/Object;)Z") => {
                let target = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries.len() as u64)?;
                    let found = entries
                        .iter()
                        .any(|(_, v)| self.sandbox_value_eq(v, &target));
                    Ok(Some(EvalValue::boolean(found)))
                })())
            }
            ("remove", "(Ljava/lang/Object;)Ljava/lang/Object;") => {
                let key = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries_snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries_snapshot.len() as u64)?;
                    let pos = entries_snapshot
                        .iter()
                        .position(|(k, _)| self.sandbox_value_eq(k, &key));
                    if let Some(idx) = pos {
                        let old = match self.android_obj_by_id_mut(recv_id) {
                            Some(AndroidObj::HashMap { entries }) if idx < entries.len() => {
                                entries.remove(idx).1
                            }
                            _ => EvalValue::Null,
                        };
                        Ok(Some(old))
                    } else {
                        Ok(Some(EvalValue::Null))
                    }
                })())
            }
            ("remove", "(Ljava/lang/Object;Ljava/lang/Object;)Z") => {
                let key = args.get(1)?.clone();
                let val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries_snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries_snapshot.len() as u64)?;
                    let pos = entries_snapshot.iter().position(|(k, v)| {
                        self.sandbox_value_eq(k, &key) && self.sandbox_value_eq(v, &val)
                    });
                    if let Some(idx) = pos {
                        if let Some(AndroidObj::HashMap { entries }) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            if idx < entries.len() {
                                entries.remove(idx);
                            }
                        }
                        Ok(Some(EvalValue::boolean(true)))
                    } else {
                        Ok(Some(EvalValue::boolean(false)))
                    }
                })())
            }
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashMap { entries }) => entries.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("isEmpty", "()Z") => Some((|| {
                self.charge(1)?;
                let empty = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashMap { entries }) => entries.is_empty(),
                    _ => true,
                };
                Ok(Some(EvalValue::boolean(empty)))
            })()),
            ("clear", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::HashMap { entries }) = self.android_obj_by_id_mut(recv_id) {
                    entries.clear();
                }
                Ok(None)
            })()),
            ("keySet", "()Ljava/util/Set;") => Some((|| {
                self.charge(1)?;
                let keys: Vec<EvalValue> = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashMap { entries }) => {
                        entries.iter().map(|(k, _)| k.clone()).collect()
                    }
                    _ => Vec::new(),
                };
                self.charge(keys.len() as u64)?;
                self.alloc_android_obj(
                    "Ljava/util/LinkedHashSet;",
                    AndroidObj::HashSet { items: keys },
                )
                .map(Some)
            })()),
            ("values", "()Ljava/util/Collection;") => Some((|| {
                self.charge(1)?;
                let vals: Vec<EvalValue> = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashMap { entries }) => {
                        entries.iter().map(|(_, v)| v.clone()).collect()
                    }
                    _ => Vec::new(),
                };
                self.charge(vals.len() as u64)?;
                self.alloc_android_obj("Ljava/util/ArrayList;", AndroidObj::ArrayList(vals))
                    .map(Some)
            })()),
            ("entrySet", "()Ljava/util/Set;") => Some((|| {
                self.charge(1)?;
                let entries = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashMap { entries }) => entries.clone(),
                    _ => Vec::new(),
                };
                self.charge(entries.len() as u64)?;
                let mut entry_objs = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    let obj = self.alloc_android_obj(
                        "Ljava/util/Map$Entry;",
                        AndroidObj::MapEntry {
                            map_id: Some(recv_id),
                            key,
                            value,
                        },
                    )?;
                    entry_objs.push(obj);
                }
                self.alloc_android_obj(
                    "Ljava/util/LinkedHashSet;",
                    AndroidObj::HashSet { items: entry_objs },
                )
                .map(Some)
            })()),
            _ => None,
        }
    }

    pub(super) fn try_map_entry_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getKey", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let key = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::MapEntry { key, .. }) => key.clone(),
                    _ => EvalValue::Null,
                };
                Ok(Some(key))
            })()),
            ("getValue", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let val = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::MapEntry { value, .. }) => value.clone(),
                    _ => EvalValue::Null,
                };
                Ok(Some(val))
            })()),
            ("setValue", "(Ljava/lang/Object;)Ljava/lang/Object;") => {
                let new_val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let (map_id, key, old_val) = match self.android_obj_by_id_mut(recv_id) {
                        Some(AndroidObj::MapEntry { map_id, key, value }) => {
                            let old = std::mem::replace(value, new_val.clone());
                            (*map_id, key.clone(), old)
                        }
                        _ => return refuse(Reason::Unmodelled, "not a Map.Entry"),
                    };
                    if let Some(mid) = map_id {
                        let entries_snapshot = match self.android_obj_by_id(mid) {
                            Some(AndroidObj::HashMap { entries }) => entries.clone(),
                            _ => Vec::new(),
                        };
                        self.charge(entries_snapshot.len() as u64)?;
                        if let Some(idx) = entries_snapshot
                            .iter()
                            .position(|(k, _)| self.sandbox_value_eq(k, &key))
                        {
                            if let Some(AndroidObj::HashMap { entries }) =
                                self.android_obj_by_id_mut(mid)
                            {
                                if let Some(slot) = entries.get_mut(idx) {
                                    slot.1 = new_val;
                                }
                            }
                        }
                    }
                    Ok(Some(old_val))
                })())
            }
            _ => None,
        }
    }

    pub(super) fn handle_hash_set_init(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        const MAX_SET_ITEMS: usize = 65_536;
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "HashSet.<init> receiver");
        };
        let mut items: Vec<EvalValue> = Vec::new();
        match desc {
            "()V" => {}
            "(I)V" | "(IF)V" => {
                if let Some(EvalValue::I32(cap)) = args.get(1) {
                    if *cap < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Illegal initial capacity"),
                            "HashSet negative capacity",
                        );
                    }
                }
            }
            "(Ljava/util/Collection;)V" => {
                let Some(coll) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "HashSet(Collection) arg");
                };
                if coll.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null Collection"),
                        "HashSet(null)",
                    );
                }
                let src = self.read_sandbox_collection_items(coll)?;
                for item in src {
                    self.charge(1u64.saturating_add(items.len() as u64))?;
                    if !items
                        .iter()
                        .any(|existing| self.sandbox_value_eq(existing, &item))
                    {
                        if items.len() >= MAX_SET_ITEMS {
                            return refuse(Reason::Budget, "HashSet item limit exceeded");
                        }
                        items.push(item);
                    }
                }
            }
            _ => return refuse(Reason::Unmodelled, "HashSet constructor"),
        }
        self.init_android_obj(&recv, class, AndroidObj::HashSet { items })?;
        Ok(None)
    }

    pub(super) fn try_hash_set_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        const MAX_SET_ITEMS: usize = 65_536;
        match (name, desc) {
            ("add", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashSet { items }) => items.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a HashSet"),
                    };
                    self.charge(snapshot.len() as u64)?;
                    if snapshot.iter().any(|x| self.sandbox_value_eq(x, &val)) {
                        return Ok(Some(EvalValue::boolean(false)));
                    }
                    let Some(AndroidObj::HashSet { items }) = self.android_obj_by_id_mut(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not a HashSet");
                    };
                    if items.len() >= MAX_SET_ITEMS {
                        return refuse(Reason::Budget, "HashSet item limit exceeded");
                    }
                    items.push(val);
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("addAll", "(Ljava/util/Collection;)Z") => {
                let coll = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if coll.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("addAll(null)"),
                            "HashSet.addAll(null)",
                        );
                    }
                    let extra = self.read_sandbox_collection_items(&coll)?;
                    let mut changed = false;
                    for val in extra {
                        let snapshot = match self.android_obj_by_id(recv_id) {
                            Some(AndroidObj::HashSet { items }) => items.clone(),
                            _ => return refuse(Reason::Unmodelled, "not a HashSet"),
                        };
                        self.charge(1u64.saturating_add(snapshot.len() as u64))?;
                        if snapshot.iter().any(|x| self.sandbox_value_eq(x, &val)) {
                            continue;
                        }
                        let Some(AndroidObj::HashSet { items }) =
                            self.android_obj_by_id_mut(recv_id)
                        else {
                            return refuse(Reason::Unmodelled, "not a HashSet");
                        };
                        if items.len() >= MAX_SET_ITEMS {
                            return refuse(Reason::Budget, "HashSet item limit exceeded");
                        }
                        items.push(val);
                        changed = true;
                    }
                    Ok(Some(EvalValue::boolean(changed)))
                })())
            }
            ("remove", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashSet { items }) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(snapshot.len() as u64)?;
                    let pos = snapshot.iter().position(|x| self.sandbox_value_eq(x, &val));
                    if let Some(idx) = pos {
                        if let Some(AndroidObj::HashSet { items }) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            if idx < items.len() {
                                items.remove(idx);
                            }
                        }
                        Ok(Some(EvalValue::boolean(true)))
                    } else {
                        Ok(Some(EvalValue::boolean(false)))
                    }
                })())
            }
            ("contains", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashSet { items }) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(snapshot.len() as u64)?;
                    let found = snapshot.iter().any(|x| self.sandbox_value_eq(x, &val));
                    Ok(Some(EvalValue::boolean(found)))
                })())
            }
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashSet { items }) => items.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("isEmpty", "()Z") => Some((|| {
                self.charge(1)?;
                let empty = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashSet { items }) => items.is_empty(),
                    _ => true,
                };
                Ok(Some(EvalValue::boolean(empty)))
            })()),
            ("clear", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::HashSet { items }) = self.android_obj_by_id_mut(recv_id) {
                    items.clear();
                }
                Ok(None)
            })()),
            ("iterator", "()Ljava/util/Iterator;") => Some((|| {
                self.charge(1)?;
                let items = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashSet { items }) => items.clone(),
                    _ => Vec::new(),
                };
                self.charge(items.len() as u64)?;
                self.alloc_android_obj(
                    "Ljava/util/Iterator;",
                    AndroidObj::CollectionIter { items, idx: 0 },
                )
                .map(Some)
            })()),
            ("toArray", "()[Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let items = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashSet { items }) => items.clone(),
                    _ => Vec::new(),
                };
                self.charge(items.len() as u64)?;
                self.heap
                    .array("[Ljava/lang/Object;", ArrData::L(items))
                    .map(Some)
            })()),
            ("toArray", "([Ljava/lang/Object;)[Ljava/lang/Object;") => {
                let dst_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if dst_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("toArray(null)"),
                            "HashSet.toArray(null)",
                        );
                    }
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashSet { items }) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(items.len() as u64)?;
                    let EvalValue::Ref(dst_id) = dst_arg else {
                        return refuse(Reason::Unmodelled, "HashSet.toArray target");
                    };
                    let (dst_ty, dst_len) = match self.heap.get(dst_id) {
                        Some(Obj::Array(a)) => (a.ty.clone(), a.data.len()),
                        _ => return refuse(Reason::Unmodelled, "HashSet.toArray non-array"),
                    };
                    if dst_len >= items.len() {
                        let arr = self.heap.array_mut(&dst_arg)?;
                        if let ArrData::L(dst) = &mut arr.data {
                            for (slot, v) in dst.iter_mut().zip(items.iter()) {
                                *slot = v.clone();
                            }
                            if let Some(term) = dst.get_mut(items.len()) {
                                *term = EvalValue::Null;
                            }
                        }
                        Ok(Some(dst_arg))
                    } else {
                        self.heap.array(&dst_ty, ArrData::L(items)).map(Some)
                    }
                })())
            }
            _ => None,
        }
    }

    pub(super) fn try_collection_iter_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("hasNext", "()Z") => Some((|| {
                self.charge(1)?;
                let has = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::CollectionIter { items, idx }) => *idx < items.len(),
                    _ => false,
                };
                Ok(Some(EvalValue::boolean(has)))
            })()),
            ("next", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let item = match self.android_obj_by_id_mut(recv_id) {
                    Some(AndroidObj::CollectionIter { items, idx }) => {
                        if let Some(v) = items.get(*idx).cloned() {
                            *idx += 1;
                            Some(v)
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                match item {
                    Some(v) => Ok(Some(v)),
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("iterator exhausted"),
                        "Iterator.next",
                    ),
                }
            })()),
            ("remove", "()V") => Some(self.charge(1).map(|()| None)),
            _ => None,
        }
    }

    // -----------------------------------------------------------------------
    // Offline C2 & Process Capture Sinks (EvalMode::Sandbox ONLY — ZERO real
    // network sockets or OS subprocesses!)
    // -----------------------------------------------------------------------

    pub(super) fn lookup_http_mock(&self, url: &str) -> (u16, Vec<u8>) {
        for mock in &self.policy.sandbox.http_mocks {
            if mock.url_prefix.is_empty() || url.contains(&*mock.url_prefix) {
                return (mock.status, mock.body.clone());
            }
        }
        (200, Vec::new())
    }

    pub(super) fn record_or_update_http_conn(&mut self, conn_id: ObjId) {
        let Some(sb) = self.sandbox.as_mut() else {
            return;
        };
        let (url, detail, event_idx) = match sb.android.objects.get(&conn_id) {
            Some(AndroidObj::HttpConn {
                url,
                method,
                headers,
                event_idx,
                ..
            }) => {
                let detail = if headers.is_empty() {
                    method.clone()
                } else {
                    let hdrs = headers
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{method} headers={{{hdrs}}}")
                };
                (url.clone(), detail, *event_idx)
            }
            _ => return,
        };
        if let Some(idx) = event_idx {
            sb.update_event(idx, None, Some(&detail));
        } else if sb.events.len() < MAX_CAPTURED_EVENTS {
            let body_opt = match sb.android.objects.get(&conn_id) {
                Some(AndroidObj::HttpConn { req_body, .. }) if !req_body.is_empty() => {
                    Some(req_body.clone())
                }
                _ => None,
            };
            let idx = sb.record_event(EvalEventKind::HttpRequest, url, detail, body_opt);
            if let Some(AndroidObj::HttpConn {
                event_idx: slot, ..
            }) = sb.android.objects.get_mut(&conn_id)
            {
                *slot = idx;
            }
        }
    }
}
