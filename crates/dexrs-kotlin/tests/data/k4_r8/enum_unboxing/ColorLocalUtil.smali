.class public final synthetic Lfx/r8test/Color$EnumUnboxingLocalUtility;
.super Ljava/lang/Object;

.method public static name(I)Ljava/lang/String;
    .registers 2
    packed-switch p0, :pswitch_data_0
    const/4 v0, 0x0
    throw v0
    :pswitch_0
    const-string v0, "RED"
    return-object v0
    :pswitch_1
    const-string v0, "GREEN"
    return-object v0
    :pswitch_2
    const-string v0, "BLUE"
    return-object v0
    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_0
        :pswitch_1
        :pswitch_2
    .end packed-switch
.end method

.method public static stringValueOf(I)Ljava/lang/String;
    .registers 2
    packed-switch p0, :pswitch_data_0
    const-string v0, "null"
    return-object v0
    :pswitch_0
    const-string v0, "RED"
    return-object v0
    :pswitch_1
    const-string v0, "GREEN"
    return-object v0
    :pswitch_2
    const-string v0, "BLUE"
    return-object v0
    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_0
        :pswitch_1
        :pswitch_2
    .end packed-switch
.end method

.method public static valueOf(Ljava/lang/String;)I
    .registers 3
    if-eqz p0, :null_err
    const-string v0, "RED"
    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v0
    if-eqz v0, :try_green
    const/4 v0, 0x1
    return v0
    :try_green
    const-string v0, "GREEN"
    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v0
    if-eqz v0, :try_blue
    const/4 v0, 0x2
    return v0
    :try_blue
    const-string v0, "BLUE"
    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v0
    if-eqz v0, :bad_arg
    const/4 v0, 0x3
    return v0
    :bad_arg
    new-instance v0, Ljava/lang/IllegalArgumentException;
    invoke-direct {v0, p0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V
    throw v0
    :null_err
    new-instance v0, Ljava/lang/NullPointerException;
    invoke-direct {v0}, Ljava/lang/NullPointerException;-><init>()V
    throw v0
.end method
