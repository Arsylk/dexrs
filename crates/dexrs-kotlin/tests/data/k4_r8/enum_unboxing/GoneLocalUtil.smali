.class public final synthetic Lfx/r8test/Gone$EnumUnboxingLocalUtility;
.super Ljava/lang/Object;

# Local utility for an enum whose class was completely deleted by R8.
.method public static name(I)Ljava/lang/String;
    .registers 2
    packed-switch p0, :pswitch_data_0
    const/4 v0, 0x0
    throw v0
    :pswitch_0
    const-string v0, "ALPHA"
    return-object v0
    :pswitch_1
    const-string v0, "BETA"
    return-object v0
    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_0
        :pswitch_1
    .end packed-switch
.end method
