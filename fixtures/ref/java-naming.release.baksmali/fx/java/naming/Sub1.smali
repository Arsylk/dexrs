.class Lfx/java/naming/Sub1;
.super Lfx/java/naming/Base1;
.source "Members.java"


# direct methods
.method constructor <init>()V
    .registers 1

    .line 79
    invoke-direct {p0}, Lfx/java/naming/Base1;-><init>()V

    return-void
.end method


# virtual methods
.method a()I
    .registers 1

    .line 82
    iget p0, p0, Lfx/java/naming/Sub1;->count:I

    add-int/lit8 p0, p0, 0x1

    return p0
.end method
