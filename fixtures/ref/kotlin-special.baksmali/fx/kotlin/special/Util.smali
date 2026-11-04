.class public final Lfx/kotlin/special/Util;
.super Ljava/lang/Object;
.source "Special.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000 \n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0003\n\u0002\u0010\u0008\n\u0000\n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u000e\n\u0002\u0018\u0002\u0008\u00c6\u0002\u0018\u00002\u00020\u0001B\t\u0008\u0002\u00a2\u0006\u0004\u0008\u0002\u0010\u0003J\u0014\u0010\u0004\u001a\u00020\u00052\u0006\u0010\u0006\u001a\u00020\u0005H\u0007b\u0002\u0008\u0007R\u0015\u0010\u0008\u001a\u00020\t8\u0006X\u0087D\u0092\u0002\u0002\u0008\n\u00a2\u0006\u0002\n\u0000"
    }
    d2 = {
        "Lfx/kotlin/special/Util;",
        "",
        "<init>",
        "()V",
        "twice",
        "",
        "x",
        "Lkotlin/jvm/JvmStatic;",
        "label",
        "",
        "Lkotlin/jvm/JvmField;"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field public static final INSTANCE:Lfx/kotlin/special/Util;

.field public static final label:Ljava/lang/String;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/special/Util;

    invoke-direct {v0}, Lfx/kotlin/special/Util;-><init>()V

    sput-object v0, Lfx/kotlin/special/Util;->INSTANCE:Lfx/kotlin/special/Util;

    .line 65
    const-string v0, "util"

    sput-object v0, Lfx/kotlin/special/Util;->label:Ljava/lang/String;

    return-void
.end method

.method private constructor <init>()V
    .registers 1

    .line 60
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static final twice(I)I
    .registers 2
    .param p0, "x"    # I
    .annotation runtime Lkotlin/jvm/JvmStatic;
    .end annotation

    .line 62
    mul-int/lit8 v0, p0, 0x2

    return v0
.end method
