.class final synthetic Lfx/kotlin/legacy/LegacyKt$references$unbound$1;
.super Lkotlin/jvm/internal/FunctionReferenceImpl;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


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
        "Lkotlin/jvm/functions/Function2<",
        "Lfx/kotlin/legacy/Scaler;",
        "Ljava/lang/Integer;",
        "Ljava/lang/Integer;",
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
.field public static final INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$unbound$1;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/legacy/LegacyKt$references$unbound$1;

    invoke-direct {v0}, Lfx/kotlin/legacy/LegacyKt$references$unbound$1;-><init>()V

    sput-object v0, Lfx/kotlin/legacy/LegacyKt$references$unbound$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$unbound$1;

    return-void
.end method

.method public constructor <init>()V
    .registers 7

    const-string v4, "scale(I)I"

    const/4 v5, 0x0

    const/4 v1, 0x2

    const-class v2, Lfx/kotlin/legacy/Scaler;

    const-string v3, "scale"

    move-object v0, p0

    invoke-direct/range {v0 .. v5}, Lkotlin/jvm/internal/FunctionReferenceImpl;-><init>(ILjava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    return-void
.end method


# virtual methods
.method public final invoke(Lfx/kotlin/legacy/Scaler;I)Ljava/lang/Integer;
    .registers 3

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 65
    invoke-virtual {p1, p2}, Lfx/kotlin/legacy/Scaler;->scale(I)I

    move-result p0

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 65
    check-cast p1, Lfx/kotlin/legacy/Scaler;

    check-cast p2, Ljava/lang/Number;

    invoke-virtual {p2}, Ljava/lang/Number;->intValue()I

    move-result p2

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/legacy/LegacyKt$references$unbound$1;->invoke(Lfx/kotlin/legacy/Scaler;I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method
