.class public final synthetic Lfx/java/inner/Inner$3;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Ljava/util/function/Function;


# instance fields
.field public final synthetic $r8$classId:B


# direct methods
.method public synthetic constructor <init>(B)V
    .registers 2

    iput-byte p1, p0, Lfx/java/inner/Inner$3;->$r8$classId:B

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final apply(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    iget-byte p0, p0, Lfx/java/inner/Inner$3;->$r8$classId:B

    packed-switch p0, :pswitch_data_0

    check-cast p1, Lfx/java/inner/Inner;

    invoke-static {p1}, Lfx/java/inner/Inner;->$r8$lambda$_kbHk0f-opJD0YIsndGhgulkbHU(Lfx/java/inner/Inner;)I

    move-result p0

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0

    :pswitch_0
    check-cast p1, Ljava/lang/Integer;

    invoke-static {p1}, Lfx/java/inner/Inner;->$r8$lambda$AWvSMy9H7g2WfHAXUVXQwDQuzZU(Ljava/lang/Integer;)[I

    move-result-object p0

    return-object p0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
