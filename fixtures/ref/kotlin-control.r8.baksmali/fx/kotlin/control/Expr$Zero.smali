.class public final Lfx/kotlin/control/Expr$Zero;
.super Lfx/kotlin/control/Expr;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/control/Expr;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Zero"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u000c\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0002\u0008\u00c6\u0002\u0018\u00002\u00020\u0001B\t\u0008\u0002\u00a2\u0006\u0004\u0008\u0002\u0010\u0003"
    }
    d2 = {
        "Lfx/kotlin/control/Expr$Zero;",
        "Lfx/kotlin/control/Expr;",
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
.field public static final INSTANCE:Lfx/kotlin/control/Expr$Zero;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/control/Expr$Zero;

    invoke-direct {v0}, Lfx/kotlin/control/Expr$Zero;-><init>()V

    sput-object v0, Lfx/kotlin/control/Expr$Zero;->INSTANCE:Lfx/kotlin/control/Expr$Zero;

    return-void
.end method

.method private constructor <init>()V
    .registers 2

    const/4 v0, 0x0

    .line 9
    invoke-direct {p0, v0}, Lfx/kotlin/control/Expr;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V

    return-void
.end method
