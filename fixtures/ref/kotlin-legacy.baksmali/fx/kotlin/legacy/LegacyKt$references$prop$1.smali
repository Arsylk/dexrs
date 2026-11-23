.class final synthetic Lfx/kotlin/legacy/LegacyKt$references$prop$1;
.super Lkotlin/jvm/internal/PropertyReference1Impl;
.source "Legacy.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/legacy/LegacyKt;->references()Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1018
    name = null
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
.field public static final INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$prop$1;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/legacy/LegacyKt$references$prop$1;

    invoke-direct {v0}, Lfx/kotlin/legacy/LegacyKt$references$prop$1;-><init>()V

    sput-object v0, Lfx/kotlin/legacy/LegacyKt$references$prop$1;->INSTANCE:Lfx/kotlin/legacy/LegacyKt$references$prop$1;

    return-void
.end method

.method constructor <init>()V
    .registers 5

    const-class v0, Lfx/kotlin/legacy/Pair2;

    const-string v1, "getB()Ljava/lang/String;"

    const/4 v2, 0x0

    const-string v3, "b"

    invoke-direct {p0, v0, v3, v1, v2}, Lkotlin/jvm/internal/PropertyReference1Impl;-><init>(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    return-void
.end method


# virtual methods
.method public get(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    .param p1, "receiver0"    # Ljava/lang/Object;

    .line 67
    move-object v0, p1

    check-cast v0, Lfx/kotlin/legacy/Pair2;

    invoke-virtual {v0}, Lfx/kotlin/legacy/Pair2;->getB()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
