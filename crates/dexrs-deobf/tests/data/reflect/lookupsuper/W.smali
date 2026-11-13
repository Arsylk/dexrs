# Writes and a lookup through Sub.class of fields Base declares; K through Base.class (the
# control); U is only read through a getter.
.class public final Lq/W;
.super Ljava/lang/Object;

.method public static vh(Ljava/lang/invoke/MethodHandles$Lookup;)V
    .registers 4
    const-class v0, Lq/Sub;
    const-string v1, "S"
    sget-object v2, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    invoke-virtual {p0, v0, v1, v2}, Ljava/lang/invoke/MethodHandles$Lookup;->findStaticVarHandle(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/VarHandle;
    move-result-object v0
    const/16 v1, 0x9
    invoke-polymorphic {v0, v1}, Ljava/lang/invoke/VarHandle;->set([Ljava/lang/Object;)V, (I)V
    return-void
.end method

.method public static setter(Ljava/lang/invoke/MethodHandles$Lookup;)V
    .registers 4
    const-class v0, Lq/Sub;
    const-string v1, "G"
    sget-object v2, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    invoke-virtual {p0, v0, v1, v2}, Ljava/lang/invoke/MethodHandles$Lookup;->findStaticSetter(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/MethodHandle;
    move-result-object v0
    const/16 v1, 0x9
    invoke-polymorphic {v0, v1}, Ljava/lang/invoke/MethodHandle;->invoke([Ljava/lang/Object;)Ljava/lang/Object;, (I)V
    return-void
.end method

.method public static getter(Ljava/lang/invoke/MethodHandles$Lookup;)V
    .registers 4
    const-class v0, Lq/Sub;
    const-string v1, "T"
    const-class v2, [I
    invoke-virtual {p0, v0, v1, v2}, Ljava/lang/invoke/MethodHandles$Lookup;->findStaticGetter(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/MethodHandle;
    move-result-object v0
    invoke-polymorphic {v0}, Ljava/lang/invoke/MethodHandle;->invoke([Ljava/lang/Object;)Ljava/lang/Object;, ()[I
    move-result-object v0
    const/4 v1, 0x0
    const/4 v2, 0x5
    aput v2, v0, v1
    return-void
.end method

.method public static control(Ljava/lang/invoke/MethodHandles$Lookup;)V
    .registers 4
    const-class v0, Lq/Base;
    const-string v1, "K"
    sget-object v2, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    invoke-virtual {p0, v0, v1, v2}, Ljava/lang/invoke/MethodHandles$Lookup;->findStaticSetter(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/MethodHandle;
    move-result-object v0
    const/16 v1, 0x9
    invoke-polymorphic {v0, v1}, Ljava/lang/invoke/MethodHandle;->invoke([Ljava/lang/Object;)Ljava/lang/Object;, (I)V
    return-void
.end method

.method public static reader(Ljava/lang/invoke/MethodHandles$Lookup;)I
    .registers 4
    const-class v0, Lq/Sub;
    const-string v1, "U"
    sget-object v2, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    invoke-virtual {p0, v0, v1, v2}, Ljava/lang/invoke/MethodHandles$Lookup;->findStaticGetter(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/MethodHandle;
    move-result-object v0
    invoke-polymorphic {v0}, Ljava/lang/invoke/MethodHandle;->invoke([Ljava/lang/Object;)Ljava/lang/Object;, ()I
    move-result v0
    return v0
.end method
