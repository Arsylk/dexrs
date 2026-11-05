.class public final Lfx/java/records34/Records34$Entry;
.super Ljava/lang/Record;
.source "Records34.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/records34/Records34;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Entry"
.end annotation

.annotation system Ldalvik/annotation/Record;
    componentAnnotationVisibilities = {
        {
            0x1t
        },
        {},
        {}
    }
    componentAnnotations = {
        {
            .subannotation Lfx/java/records34/Records34$Label;
                value = "key"
            .end subannotation
        },
        {},
        {}
    }
    componentNames = {
        "key",
        "value",
        "weight"
    }
    componentSignatures = {
        .subannotation Ldalvik/annotation/Signature;
            value = {
                "TK;"
            }
        .end subannotation,
        .subannotation Ldalvik/annotation/Signature;
            value = {
                "TV;"
            }
        .end subannotation,
        null
    }
    componentTypes = {
        Ljava/lang/Comparable;,
        Ljava/lang/Object;,
        D
    }
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<K::",
        "Ljava/lang/Comparable<",
        "TK;>;V:",
        "Ljava/lang/Object;",
        ">",
        "Ljava/lang/Record;"
    }
.end annotation


# instance fields
.field private final key:Ljava/lang/Comparable;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "TK;"
        }
    .end annotation

    .annotation runtime Lfx/java/records34/Records34$Label;
        value = "key"
    .end annotation
.end field

.field private final value:Ljava/lang/Object;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "TV;"
        }
    .end annotation
.end field

.field private final weight:D


# direct methods
.method public constructor <init>(Ljava/lang/Comparable;Ljava/lang/Object;D)V
    .registers 5
    .param p1    # Ljava/lang/Comparable;
        .annotation runtime Lfx/java/records34/Records34$Label;
            value = "key"
        .end annotation
    .end param
    .param p3, "weight"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "key",
            "value",
            "weight"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(TK;TV;D)V"
        }
    .end annotation

    .line 57
    .local p0, "this":Lfx/java/records34/Records34$Entry;, "Lfx/java/records34/Records34$Entry<TK;TV;>;"
    .local p1, "key":Ljava/lang/Comparable;, "TK;"
    .local p2, "value":Ljava/lang/Object;, "TV;"
    invoke-direct {p0}, Ljava/lang/Record;-><init>()V

    iput-object p1, p0, Lfx/java/records34/Records34$Entry;->key:Ljava/lang/Comparable;

    iput-object p2, p0, Lfx/java/records34/Records34$Entry;->value:Ljava/lang/Object;

    iput-wide p3, p0, Lfx/java/records34/Records34$Entry;->weight:D

    return-void
.end method

.method public static of(Ljava/lang/Comparable;Ljava/lang/Object;)Lfx/java/records34/Records34$Entry;
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "key",
            "value"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<K::",
            "Ljava/lang/Comparable<",
            "TK;>;V:",
            "Ljava/lang/Object;",
            ">(TK;TV;)",
            "Lfx/java/records34/Records34$Entry<",
            "TK;TV;>;"
        }
    .end annotation

    .line 59
    .local p0, "key":Ljava/lang/Comparable;, "TK;"
    .local p1, "value":Ljava/lang/Object;, "TV;"
    new-instance v0, Lfx/java/records34/Records34$Entry;

    const-wide/high16 v1, 0x3ff0000000000000L    # 1.0

    invoke-direct {v0, p0, p1, v1, v2}, Lfx/java/records34/Records34$Entry;-><init>(Ljava/lang/Comparable;Ljava/lang/Object;D)V

    return-object v0
.end method


# virtual methods
.method public before(Lfx/java/records34/Records34$Entry;)Z
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "other"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lfx/java/records34/Records34$Entry<",
            "TK;*>;)Z"
        }
    .end annotation

    .line 63
    .local p0, "this":Lfx/java/records34/Records34$Entry;, "Lfx/java/records34/Records34$Entry<TK;TV;>;"
    .local p1, "other":Lfx/java/records34/Records34$Entry;, "Lfx/java/records34/Records34$Entry<TK;*>;"
    iget-object v0, p0, Lfx/java/records34/Records34$Entry;->key:Ljava/lang/Comparable;

    iget-object v1, p1, Lfx/java/records34/Records34$Entry;->key:Ljava/lang/Comparable;

    invoke-interface {v0, v1}, Ljava/lang/Comparable;->compareTo(Ljava/lang/Object;)I

    move-result v0

    if-gez v0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public final equals(Ljava/lang/Object;)Z
    .registers 3
    .param p1, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 57
    .local p0, "this":Lfx/java/records34/Records34$Entry;, "Lfx/java/records34/Records34$Entry<TK;TV;>;"
    invoke-custom {p0, p1}, call_site_0("equals", (Lfx/java/records34/Records34$Entry;Ljava/lang/Object;)Z, Lfx/java/records34/Records34$Entry;, "key;value;weight", instance-get@Lfx/java/records34/Records34$Entry;->key:Ljava/lang/Comparable;, instance-get@Lfx/java/records34/Records34$Entry;->value:Ljava/lang/Object;, instance-get@Lfx/java/records34/Records34$Entry;->weight:D)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 2

    .line 57
    .local p0, "this":Lfx/java/records34/Records34$Entry;, "Lfx/java/records34/Records34$Entry<TK;TV;>;"
    invoke-custom {p0}, call_site_1("hashCode", (Lfx/java/records34/Records34$Entry;)I, Lfx/java/records34/Records34$Entry;, "key;value;weight", instance-get@Lfx/java/records34/Records34$Entry;->key:Ljava/lang/Comparable;, instance-get@Lfx/java/records34/Records34$Entry;->value:Ljava/lang/Object;, instance-get@Lfx/java/records34/Records34$Entry;->weight:D)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result v0

    return v0
.end method

.method public key()Ljava/lang/Comparable;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()TK;"
        }
    .end annotation

    .annotation runtime Lfx/java/records34/Records34$Label;
        value = "key"
    .end annotation

    .line 57
    .local p0, "this":Lfx/java/records34/Records34$Entry;, "Lfx/java/records34/Records34$Entry<TK;TV;>;"
    iget-object v0, p0, Lfx/java/records34/Records34$Entry;->key:Ljava/lang/Comparable;

    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 2

    .line 57
    .local p0, "this":Lfx/java/records34/Records34$Entry;, "Lfx/java/records34/Records34$Entry<TK;TV;>;"
    invoke-custom {p0}, call_site_2("toString", (Lfx/java/records34/Records34$Entry;)Ljava/lang/String;, Lfx/java/records34/Records34$Entry;, "key;value;weight", instance-get@Lfx/java/records34/Records34$Entry;->key:Ljava/lang/Comparable;, instance-get@Lfx/java/records34/Records34$Entry;->value:Ljava/lang/Object;, instance-get@Lfx/java/records34/Records34$Entry;->weight:D)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public value()Ljava/lang/Object;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()TV;"
        }
    .end annotation

    .line 57
    .local p0, "this":Lfx/java/records34/Records34$Entry;, "Lfx/java/records34/Records34$Entry<TK;TV;>;"
    iget-object v0, p0, Lfx/java/records34/Records34$Entry;->value:Ljava/lang/Object;

    return-object v0
.end method

.method public weight()D
    .registers 3

    .line 57
    .local p0, "this":Lfx/java/records34/Records34$Entry;, "Lfx/java/records34/Records34$Entry<TK;TV;>;"
    iget-wide v0, p0, Lfx/java/records34/Records34$Entry;->weight:D

    return-wide v0
.end method
