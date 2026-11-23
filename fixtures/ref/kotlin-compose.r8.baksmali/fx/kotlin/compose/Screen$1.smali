.class public final synthetic Lfx/kotlin/compose/Screen$1;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# instance fields
.field public final synthetic f$0:Lfx/kotlin/compose/Screen;

.field public final synthetic f$1:Ljava/lang/String;

.field public final synthetic f$2:I

.field public final synthetic f$3:I


# direct methods
.method public synthetic constructor <init>(Lfx/kotlin/compose/Screen;Ljava/lang/String;II)V
    .registers 5

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/compose/Screen$1;->f$0:Lfx/kotlin/compose/Screen;

    iput-object p2, p0, Lfx/kotlin/compose/Screen$1;->f$1:Ljava/lang/String;

    iput p3, p0, Lfx/kotlin/compose/Screen$1;->f$2:I

    iput p4, p0, Lfx/kotlin/compose/Screen$1;->f$3:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 9

    move-object v4, p1

    check-cast v4, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result v5

    iget-object v0, p0, Lfx/kotlin/compose/Screen$1;->f$0:Lfx/kotlin/compose/Screen;

    iget-object v1, p0, Lfx/kotlin/compose/Screen$1;->f$1:Ljava/lang/String;

    iget v2, p0, Lfx/kotlin/compose/Screen$1;->f$2:I

    iget v3, p0, Lfx/kotlin/compose/Screen$1;->f$3:I

    invoke-static/range {v0 .. v5}, Lfx/kotlin/compose/Screen;->$r8$lambda$VKRKK1SCYd1dXuOJT5xKd6NoNAw(Lfx/kotlin/compose/Screen;Ljava/lang/String;IILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method
