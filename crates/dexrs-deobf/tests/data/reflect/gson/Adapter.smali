# gson's reflective adapter: Field.set on getDeclaredFields() of a class named at run time.
.class public final Lg/Adapter;
.super Ljava/lang/Object;

.method public static bind(Ljava/lang/Object;Ljava/lang/String;)V
    .registers 6
    invoke-static {p1}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Class;->getDeclaredFields()[Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x0
    aget-object v2, v0, v1
    const/4 v3, 0x1
    invoke-virtual {v2, v3}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    const/4 v3, 0x0
    invoke-virtual {v2, p0, v3}, Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V
    return-void
.end method
