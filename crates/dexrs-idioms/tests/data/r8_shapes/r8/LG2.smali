.class public final synthetic Lr8/LG2;
.super Ljava/lang/Object;

.implements Ljava/util/function/Supplier;

.field public final synthetic $r8$classId:I

.method public synthetic constructor <init>(I)V
    .registers 2
    iput p1, p0, Lr8/LG2;->$r8$classId:I
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final get()Ljava/lang/Object;
    .registers 2
    iget v0, p0, Lr8/LG2;->$r8$classId:I
    packed-switch v0, :pswitch_data_0
    invoke-static {}, Lr8/LGUser;->name()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :pswitch_0
    new-instance v0, Lr8/LGUser;
    invoke-direct {v0}, Lr8/LGUser;-><init>()V
    return-object v0
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
