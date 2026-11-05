.class public Lfx/Payloads;
.super Ljava/lang/Object;


# direct methods
.method public static sw(I)I
    .registers 2

    packed-switch p0, :pswitch_data_0

    sparse-switch p0, :sswitch_data_0

    packed-switch p0, :pswitch_data_1

    fill-array-data v0, :array_0

    :pswitch_0
    :sswitch_0
    const/4 v0, 0x1

    return v0

    :pswitch_1
    :sswitch_1
    return p0

    nop

    :pswitch_data_0
    .packed-switch -0x1
        :pswitch_0
        :pswitch_1
    .end packed-switch

    :pswitch_2
    :pswitch_3
    # .packed-switch 0x5
    #     +3
    # .end packed-switch

    :sswitch_data_0
    .sparse-switch
        0x1 -> :sswitch_0
        0x100 -> :sswitch_1
    .end sparse-switch

    # .packed-switch 0x0
    # .end packed-switch

    :array_0
    .array-data 4
        0x3fc00000    # 1.5f
        0x1
        -0x1
    .end array-data

    :pswitch_data_1
    .packed-switch -0x1
        :pswitch_2
        :pswitch_3
    .end packed-switch
.end method
