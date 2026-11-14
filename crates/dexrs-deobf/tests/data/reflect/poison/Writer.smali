# One Field.set whose Field comes from Pa's declared fields or from those of the class of an
# object of static type Pa (Pa and its subclasses): the two sets of the write overlap on Pa's
# fields, which it poisons once each.
.class public final Lq/Writer;
.super Ljava/lang/Object;

.method public static set(ZLq/Pa;Ljava/lang/Object;)V
    .registers 6
    if-eqz p0, :other
    const-class v0, Lq/Pa;
    goto :fields
    :other
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v0
    :fields
    invoke-virtual {v0}, Ljava/lang/Class;->getDeclaredFields()[Ljava/lang/reflect/Field;
    move-result-object v1
    const/4 v2, 0x0
    aget-object v1, v1, v2
    const/4 v3, 0x0
    invoke-virtual {v1, v3, p2}, Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V
    return-void
.end method
