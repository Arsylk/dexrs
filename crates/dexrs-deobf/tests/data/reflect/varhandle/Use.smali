.class public final Lv/Use;
.super Ljava/lang/Object;

.method public static inst(Ljava/lang/invoke/MethodHandles$Lookup;Lv/Box;)V
    .registers 5
    const-class v0, Lv/Box;
    const-string v1, "x"
    sget-object v2, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    invoke-virtual {p0, v0, v1, v2}, Ljava/lang/invoke/MethodHandles$Lookup;->findVarHandle(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/VarHandle;
    move-result-object v0
    const/4 v1, 0x5
    invoke-polymorphic {v0, p1, v1}, Ljava/lang/invoke/VarHandle;->set([Ljava/lang/Object;)V, (Lv/Box;I)V
    return-void
.end method

.method public static stat(Ljava/lang/invoke/MethodHandles$Lookup;)V
    .registers 4
    const-class v0, Lv/Box;
    const-string v1, "S"
    sget-object v2, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    invoke-virtual {p0, v0, v1, v2}, Ljava/lang/invoke/MethodHandles$Lookup;->findStaticVarHandle(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/VarHandle;
    move-result-object v0
    const/16 v1, 0x9
    invoke-polymorphic {v0, v1}, Ljava/lang/invoke/VarHandle;->set([Ljava/lang/Object;)V, (I)V
    return-void
.end method
