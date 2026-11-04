.class public final enum Lfx/java/annotations/Annotations$Tagged;
.super Ljava/lang/Enum;
.source "Annotations.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/annotations/Annotations;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4019
    name = "Tagged"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lfx/java/annotations/Annotations$Tagged;",
        ">;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[Lfx/java/annotations/Annotations$Tagged;

.field public static final enum A:Lfx/java/annotations/Annotations$Tagged;
    .annotation runtime Lfx/java/annotations/Annotations$Marker;
    .end annotation
.end field

.field public static final enum B:Lfx/java/annotations/Annotations$Tagged;
    .annotation runtime Lfx/java/annotations/Annotations$Named;
        value = "b"
    .end annotation
.end field

.field public static final enum C:Lfx/java/annotations/Annotations$Tagged;


# direct methods
.method private static synthetic $values()[Lfx/java/annotations/Annotations$Tagged;
    .registers 3

    .line 168
    sget-object v0, Lfx/java/annotations/Annotations$Tagged;->A:Lfx/java/annotations/Annotations$Tagged;

    sget-object v1, Lfx/java/annotations/Annotations$Tagged;->B:Lfx/java/annotations/Annotations$Tagged;

    sget-object v2, Lfx/java/annotations/Annotations$Tagged;->C:Lfx/java/annotations/Annotations$Tagged;

    filled-new-array {v0, v1, v2}, [Lfx/java/annotations/Annotations$Tagged;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 3

    .line 169
    new-instance v0, Lfx/java/annotations/Annotations$Tagged;

    const-string v1, "A"

    const/4 v2, 0x0

    invoke-direct {v0, v1, v2}, Lfx/java/annotations/Annotations$Tagged;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/annotations/Annotations$Tagged;->A:Lfx/java/annotations/Annotations$Tagged;

    .line 170
    new-instance v0, Lfx/java/annotations/Annotations$Tagged;

    const-string v1, "B"

    const/4 v2, 0x1

    invoke-direct {v0, v1, v2}, Lfx/java/annotations/Annotations$Tagged;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/annotations/Annotations$Tagged;->B:Lfx/java/annotations/Annotations$Tagged;

    .line 171
    new-instance v0, Lfx/java/annotations/Annotations$Tagged;

    const-string v1, "C"

    const/4 v2, 0x2

    invoke-direct {v0, v1, v2}, Lfx/java/annotations/Annotations$Tagged;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/annotations/Annotations$Tagged;->C:Lfx/java/annotations/Annotations$Tagged;

    .line 168
    invoke-static {}, Lfx/java/annotations/Annotations$Tagged;->$values()[Lfx/java/annotations/Annotations$Tagged;

    move-result-object v0

    sput-object v0, Lfx/java/annotations/Annotations$Tagged;->$VALUES:[Lfx/java/annotations/Annotations$Tagged;

    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x1000,
            0x1000
        }
        names = {
            "$enum$name",
            "$enum$ordinal"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()V"
        }
    .end annotation

    .line 168
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lfx/java/annotations/Annotations$Tagged;
    .registers 2
    .param p0, "name"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8000
        }
        names = {
            "name"
        }
    .end annotation

    .line 168
    const-class v0, Lfx/java/annotations/Annotations$Tagged;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lfx/java/annotations/Annotations$Tagged;

    return-object v0
.end method

.method public static values()[Lfx/java/annotations/Annotations$Tagged;
    .registers 1

    .line 168
    sget-object v0, Lfx/java/annotations/Annotations$Tagged;->$VALUES:[Lfx/java/annotations/Annotations$Tagged;

    invoke-virtual {v0}, [Lfx/java/annotations/Annotations$Tagged;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lfx/java/annotations/Annotations$Tagged;

    return-object v0
.end method
