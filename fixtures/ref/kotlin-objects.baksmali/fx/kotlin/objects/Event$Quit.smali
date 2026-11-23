.class public final Lfx/kotlin/objects/Event$Quit;
.super Lfx/kotlin/objects/Event;
.source "Objects.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/objects/Event;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Quit"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0010\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0010\u000e\u0008\u00c6\u0002\u0018\u00002\u00020\u0001B\t\u0008\u0002\u00a2\u0006\u0004\u0008\u0002\u0010\u0003J\n\u0010\u0004\u001a\u00020\u0005H\u0096\u0080\u0004"
    }
    d2 = {
        "Lfx/kotlin/objects/Event$Quit;",
        "Lfx/kotlin/objects/Event;",
        "<init>",
        "()V",
        "toString",
        ""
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
.field public static final INSTANCE:Lfx/kotlin/objects/Event$Quit;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/objects/Event$Quit;

    invoke-direct {v0}, Lfx/kotlin/objects/Event$Quit;-><init>()V

    sput-object v0, Lfx/kotlin/objects/Event$Quit;->INSTANCE:Lfx/kotlin/objects/Event$Quit;

    return-void
.end method

.method private constructor <init>()V
    .registers 3

    .line 18
    const/4 v0, 0x0

    const/4 v1, 0x0

    invoke-direct {p0, v0, v1}, Lfx/kotlin/objects/Event;-><init>(ILkotlin/jvm/internal/DefaultConstructorMarker;)V

    return-void
.end method


# virtual methods
.method public toString()Ljava/lang/String;
    .registers 2

    .line 19
    const-string v0, "Quit!"

    return-object v0
.end method
