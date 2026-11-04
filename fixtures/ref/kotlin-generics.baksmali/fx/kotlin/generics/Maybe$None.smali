.class public final Lfx/kotlin/generics/Maybe$None;
.super Lfx/kotlin/generics/Maybe;
.source "Generics.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/generics/Maybe;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "None"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0010\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0010\u0001\n\u0002\u0008\u0002\u0008\u00c6\u0002\u0018\u00002\u0008\u0012\u0004\u0012\u00020\u00020\u0001B\t\u0008\u0002\u00a2\u0006\u0004\u0008\u0003\u0010\u0004"
    }
    d2 = {
        "Lfx/kotlin/generics/Maybe$None;",
        "Lfx/kotlin/generics/Maybe;",
        "",
        "<init>",
        "()V"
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
.field public static final INSTANCE:Lfx/kotlin/generics/Maybe$None;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/generics/Maybe$None;

    invoke-direct {v0}, Lfx/kotlin/generics/Maybe$None;-><init>()V

    sput-object v0, Lfx/kotlin/generics/Maybe$None;->INSTANCE:Lfx/kotlin/generics/Maybe$None;

    return-void
.end method

.method private constructor <init>()V
    .registers 2

    .line 69
    const/4 v0, 0x0

    invoke-direct {p0, v0}, Lfx/kotlin/generics/Maybe;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V

    return-void
.end method
