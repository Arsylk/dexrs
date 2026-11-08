.class public final synthetic Lr8/LG;
.super Ljava/lang/Object;

.implements Ljava/util/function/Supplier;

.field public final synthetic $r8$classId:B

.method public synthetic constructor <init>(B)V
    .registers 2
    iput-byte p1, p0, Lr8/LG;->$r8$classId:B
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final get()Ljava/lang/Object;
    .registers 2
    iget-byte v0, p0, Lr8/LG;->$r8$classId:B
    packed-switch v0, :pswitch_data_0
    new-instance v0, Lr8/LGUser;
    invoke-direct {v0}, Lr8/LGUser;-><init>()V
    return-object v0
    :pswitch_0
    invoke-static {}, Lr8/LGUser;->name()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :pswitch_1
    invoke-static {}, Lr8/LGUser;->lambda$c$0()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
        :pswitch_1
    .end packed-switch
.end method
