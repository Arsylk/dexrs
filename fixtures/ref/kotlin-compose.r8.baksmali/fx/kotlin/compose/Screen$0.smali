.class public final synthetic Lfx/kotlin/compose/Screen$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# instance fields
.field public final synthetic $r8$classId:B

.field public final synthetic f$0:Ljava/lang/Object;

.field public final synthetic f$1:I

.field public final synthetic f$2:I


# direct methods
.method public synthetic constructor <init>(ILjava/lang/String;I)V
    .registers 5

    const/4 v0, 0x1

    iput-byte v0, p0, Lfx/kotlin/compose/Screen$0;->$r8$classId:B

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/compose/Screen$0;->f$1:I

    iput-object p2, p0, Lfx/kotlin/compose/Screen$0;->f$0:Ljava/lang/Object;

    iput p3, p0, Lfx/kotlin/compose/Screen$0;->f$2:I

    return-void
.end method

.method public synthetic constructor <init>(Lfx/kotlin/compose/Screen;II)V
    .registers 5

    const/4 v0, 0x0

    iput-byte v0, p0, Lfx/kotlin/compose/Screen$0;->$r8$classId:B

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/compose/Screen$0;->f$0:Ljava/lang/Object;

    iput p2, p0, Lfx/kotlin/compose/Screen$0;->f$1:I

    iput p3, p0, Lfx/kotlin/compose/Screen$0;->f$2:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    iget-byte v0, p0, Lfx/kotlin/compose/Screen$0;->$r8$classId:B

    iget v1, p0, Lfx/kotlin/compose/Screen$0;->f$2:I

    iget-object v2, p0, Lfx/kotlin/compose/Screen$0;->f$0:Ljava/lang/Object;

    iget p0, p0, Lfx/kotlin/compose/Screen$0;->f$1:I

    packed-switch v0, :pswitch_data_0

    check-cast v2, Ljava/lang/String;

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    invoke-static {p0, v2, v1, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$7JDAjvaex3_Q6FPUgvR2qFAk7Pg(ILjava/lang/String;ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_0
    check-cast v2, Lfx/kotlin/compose/Screen;

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    invoke-static {v2, p0, v1, p1, p2}, Lfx/kotlin/compose/Screen;->$r8$lambda$fq06hw-jJNgoG0iZNddMo5Fs8Qc(Lfx/kotlin/compose/Screen;IILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
