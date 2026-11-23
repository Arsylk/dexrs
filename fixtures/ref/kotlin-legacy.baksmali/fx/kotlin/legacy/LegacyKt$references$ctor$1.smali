.class final synthetic Lfx/kotlin/legacy/LegacyKt$references$ctor$1;
.super Lkotlin/jvm/internal/FunctionReferenceImpl;
.source "Legacy.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/legacy/LegacyKt;->references()Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1018
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lkotlin/jvm/internal/FunctionReferenceImpl;",
        "Lkotlin/jvm/functions/Function1<",
        "Ljava/lang/Integer;",
        "Lfx/kotlin/legacy/Scaler;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    k = 0x3
    mv = {
        0x2,
        0x0,
        0x0
    }
    xi = 0x530
.end annotation


# static fields
.field public static final INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$ctor$1;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/legacy/LegacyKt$references$ctor$1;

    invoke-direct {v0}, Lfx/kotlin/legacy/LegacyKt$references$ctor$1;-><init>()V

    sput-object v0, Lfx/kotlin/legacy/LegacyKt$references$ctor$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$ctor$1;

    return-void
.end method

.method constructor <init>()V
    .registers 7

    const-class v2, Lfx/kotlin/legacy/Scaler;

    const-string v4, "<init>(I)V"

    const/4 v5, 0x0

    const/4 v1, 0x1

    const-string v3, "<init>"

    move-object v0, p0

    invoke-direct/range {v0 .. v5}, Lkotlin/jvm/internal/FunctionReferenceImpl;-><init>(ILjava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    return-void
.end method


# virtual methods
.method public final invoke(I)Lfx/kotlin/legacy/Scaler;
    .registers 3
    .param p1, "p0"    # I

    .line 66
    new-instance v0, Lfx/kotlin/legacy/Scaler;

    invoke-direct {v0, p1}, Lfx/kotlin/legacy/Scaler;-><init>(I)V

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    .param p1, "p1"    # Ljava/lang/Object;

    .line 66
    move-object v0, p1

    check-cast v0, Ljava/lang/Number;

    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    move-result v0

    invoke-virtual {p0, v0}, Lfx/kotlin/legacy/LegacyKt$references$ctor$1;->invoke(I)Lfx/kotlin/legacy/Scaler;

    move-result-object v0

    return-object v0
.end method
