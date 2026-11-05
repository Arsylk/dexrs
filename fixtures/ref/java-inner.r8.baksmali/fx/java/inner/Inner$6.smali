.class public final synthetic Lfx/java/inner/Inner$6;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Ljava/util/function/Supplier;


# instance fields
.field public final synthetic $r8$classId:B


# direct methods
.method public synthetic constructor <init>(B)V
    .registers 2

    iput-byte p1, p0, Lfx/java/inner/Inner$6;->$r8$classId:B

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final get()Ljava/lang/Object;
    .registers 1

    iget-byte p0, p0, Lfx/java/inner/Inner$6;->$r8$classId:B

    packed-switch p0, :pswitch_data_0

    new-instance p0, Lfx/java/inner/Inner;

    invoke-direct {p0}, Lfx/java/inner/Inner;-><init>()V

    return-object p0

    :pswitch_0
    invoke-static {}, Lfx/java/inner/Inner;->$r8$lambda$BmBl5z5Gck5NI0LhuMz30uohMhM()Ljava/lang/String;

    move-result-object p0

    return-object p0

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
