.class public final Lfx/kotlin/functions/FunctionsKt$useAll$$inlined$twice$1;
.super Ljava/lang/Object;
.source "Functions.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/functions/FunctionsKt;->useAll()Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Object;",
        "Lkotlin/jvm/functions/Function1<",
        "Ljava/lang/Integer;",
        "Ljava/lang/Integer;",
        ">;"
    }
.end annotation

.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nFunctions.kt\nKotlin\n*S Kotlin\n*F\n+ 1 Functions.kt\nfx/kotlin/functions/FunctionsKt$twice$1\n+ 2 Functions.kt\nfx/kotlin/functions/FunctionsKt\n*L\n1#1,140:1\n125#2:141\n*E\n"
.end annotation

.annotation runtime Lkotlin/Metadata;
    k = 0x3
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x330
.end annotation


# instance fields
.field final synthetic $h:Lkotlin/jvm/functions/Function1;


# direct methods
.method public constructor <init>(Lkotlin/jvm/functions/Function1;)V
    .registers 2

    iput-object p1, p0, Lfx/kotlin/functions/FunctionsKt$useAll$$inlined$twice$1;->$h:Lkotlin/jvm/functions/Function1;

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke(I)Ljava/lang/Integer;
    .registers 5
    .param p1, "x"    # I

    .line 87
    move v0, p1

    .local v0, "it":I
    const/4 v1, 0x0

    .line 141
    .local v1, "$i$a$-twice-FunctionsKt$useAll$t$1":I
    add-int/lit8 v0, v0, 0x1

    .line 87
    .end local v0    # "it":I
    .end local v1    # "$i$a$-twice-FunctionsKt$useAll$t$1":I
    nop

    .restart local v0    # "it":I
    const/4 v1, 0x0

    .line 141
    .restart local v1    # "$i$a$-twice-FunctionsKt$useAll$t$1":I
    add-int/lit8 v0, v0, 0x1

    .line 87
    .end local v0    # "it":I
    .end local v1    # "$i$a$-twice-FunctionsKt$useAll$t$1":I
    iget-object v1, p0, Lfx/kotlin/functions/FunctionsKt$useAll$$inlined$twice$1;->$h:Lkotlin/jvm/functions/Function1;

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v2

    invoke-interface {v1, v2}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljava/lang/Number;

    invoke-virtual {v1}, Ljava/lang/Number;->intValue()I

    move-result v1

    add-int/2addr v0, v1

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    .param p1, "p1"    # Ljava/lang/Object;

    .line 87
    move-object v0, p1

    check-cast v0, Ljava/lang/Number;

    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    move-result v0

    invoke-virtual {p0, v0}, Lfx/kotlin/functions/FunctionsKt$useAll$$inlined$twice$1;->invoke(I)Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method
