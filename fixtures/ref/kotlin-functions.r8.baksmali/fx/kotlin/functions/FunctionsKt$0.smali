.class public final synthetic Lfx/kotlin/functions/FunctionsKt$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# instance fields
.field public final synthetic $r8$classId:B


# direct methods
.method public synthetic constructor <init>(B)V
    .registers 2

    iput-byte p1, p0, Lfx/kotlin/functions/FunctionsKt$0;->$r8$classId:B

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    iget-byte p0, p0, Lfx/kotlin/functions/FunctionsKt$0;->$r8$classId:B

    packed-switch p0, :pswitch_data_0

    check-cast p1, Ljava/lang/StringBuilder;

    invoke-static {p1}, Lfx/kotlin/functions/FunctionsKt;->$r8$lambda$NOrn50cPHZVpxsxFO5K137x5oUI(Ljava/lang/StringBuilder;)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_0
    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p0

    invoke-static {p0}, Lfx/kotlin/functions/FunctionsKt;->$r8$lambda$3csGx8mlfF0ysX29l8T5uqeraW8(I)I

    move-result p0

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
